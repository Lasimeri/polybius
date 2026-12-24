//! Port of `packages/shared/src/plugin-marketplaces.ts`: the default plugin marketplaces.
//!
//! Deviation (the owner bans every connection to the original's vendor): the original's list
//! also holds the vendor's own marketplace, [`ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID`] with a
//! manifest address on the vendor's CDN, and `resolveDefaultPluginMarketplaces` keeps it while
//! the official marketplace switch is on. Here neither list ever holds it, whatever the switch
//! says, so nothing seeds, stores or refreshes that address. The id keeps its meaning for the
//! local built-in plugins. `lanes/t23/plugin_marketplaces_probe.ts` records the original with
//! the switch off and on; `tests/vendor_hosts.rs` tests both states here.

use serde::{Deserialize, Serialize};

/// A marketplace seeded by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultPluginMarketplace {
    /// The marketplace id.
    pub id: String,
    /// Where it comes from.
    pub source: String,
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The number of plugins.
    pub plugin_count: u64,
    /// When it was last updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
}

/// The id of the official ZCode plugin marketplace.
pub const ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID: &str = "zcode-plugins-official";

/// The official Claude Code marketplace (a GitHub git source). ZCode does not depend on it:
/// while GitHub is unreachable its refresh fails, and that failure must not bother the user;
/// the UI silences refresh failures of this id (for any reason).
pub const CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID: &str = "claude-plugins-official";

/// Shared by the three resource discoveries of Settings; the bootstrap unit test compares it
/// mechanically with `defaultEnabled` of the official definitions.
pub const DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS: [&str; 11] = [
    "browser-use@zcode-plugins-official",
    "image-search@zcode-plugins-official",
    "documents@zcode-plugins-official",
    "pdf@zcode-plugins-official",
    "presentations@zcode-plugins-official",
    "spreadsheets@zcode-plugins-official",
    // The node_repl host: not in the marketplace, never shown to users, contributes no skill /
    // command / subagent, but must always be available: node_repl's registration gate is
    // "Browser Use or Computer Use enabled", and the host itself takes no part in that
    // decision. Browser Use is on by default; a host off by default would leave it without a
    // host from the start.
    "node-repl-host@zcode-plugins-official",
    "skill-creator@zcode-plugins-official",
    "plugin-creator@zcode-plugins-official",
    "zcode-guide@zcode-plugins-official",
    // visualize (interactive views) was marked defaultEnabled in the CLI definition when it
    // came with the UI plugins, but was missing here, so Settings treated it as off by default,
    // unlike its real CLI state. Computer control went back to off by default, so computer-use
    // is not listed. This set must match the plugins marked defaultEnabled in
    // official-plugin-definitions.ts one for one; the bootstrap unit test "Settings default
    // set equals the CLI's official plugin declarations" compares them mechanically.
    "visualize@zcode-plugins-official",
];

/// The marketplace sources built in to this program (without the vendor's, see the file
/// comment).
pub fn default_plugin_marketplaces() -> Vec<DefaultPluginMarketplace> {
    vec![DefaultPluginMarketplace {
        id: CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
        source: "anthropics/claude-plugins-official".to_owned(),
        name: CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
        description: "Directory of popular Claude Code extensions including development tools, productivity plugins, and MCP integrations".to_owned(),
        // Only the official catalog source is built in, no remote manifest snapshot is
        // packaged; the count is unknown before the first refresh.
        plugin_count: 0,
        last_updated: None,
    }]
}

/// The marketplaces to seed. The original drops the vendor's entry here while the official
/// marketplace switch is off; that entry does not exist in this program, so the switch has
/// nothing left to decide.
pub fn resolve_default_plugin_marketplaces() -> Vec<DefaultPluginMarketplace> {
    default_plugin_marketplaces()
}

/// The "public" section of the store has one ZCode official marketplace id; built-in and CDN
/// no longer split identities.
pub const PUBLIC_STORE_MARKETPLACE_IDS: [&str; 1] = [ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID];

/// Whether `id` is a public store marketplace.
pub fn is_public_store_marketplace_id(id: &str) -> bool {
    PUBLIC_STORE_MARKETPLACE_IDS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lanes/t23/plugin_marketplaces_probe.out`, the line of the switch off; that no list holds
    /// the vendor's entry with the switch on is tested in `tests/vendor_hosts.rs`.
    #[test]
    fn the_resolved_list_and_the_ids_equal_the_original_with_the_switch_off() {
        assert_eq!(
            serde_json::to_string(&resolve_default_plugin_marketplaces()).expect("json"),
            r#"[{"id":"claude-plugins-official","source":"anthropics/claude-plugins-official","name":"claude-plugins-official","description":"Directory of popular Claude Code extensions including development tools, productivity plugins, and MCP integrations","pluginCount":0}]"#
        );
        for (id, public) in [
            ("zcode-plugins-official", true),
            ("claude-plugins-official", false),
            ("", false),
            ("mine", false),
        ] {
            assert_eq!(is_public_store_marketplace_id(id), public, "{id}");
        }
        assert_eq!(
            DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS
                .map(|id| id.trim_end_matches("@zcode-plugins-official")),
            [
                "browser-use",
                "image-search",
                "documents",
                "pdf",
                "presentations",
                "spreadsheets",
                "node-repl-host",
                "skill-creator",
                "plugin-creator",
                "zcode-guide",
                "visualize",
            ]
        );
    }
}
