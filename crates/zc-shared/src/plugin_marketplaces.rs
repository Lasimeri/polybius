//! Port of `packages/shared/src/plugin-marketplaces.ts`: the default plugin marketplaces.

use serde::{Deserialize, Serialize};

use crate::official_platform_policy::{OfficialServiceKey, is_official_service_enabled};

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

/// The official marketplace sources. Whether one joins the default set is decided by the
/// marketplace switch (see [`resolve_default_plugin_marketplaces`]); while off it is not seeded,
/// keeping the audited build disconnected by default.
pub fn default_plugin_marketplaces() -> Vec<DefaultPluginMarketplace> {
    vec![
        // The single official ZCode marketplace: the local seed shard and the CDN shard are
        // merged in the agent storage. The name of the CDN manifest must equal this canonical
        // id.
        DefaultPluginMarketplace {
            id: ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
            source: "https://cdn-zcode.z.ai/zcode/official-plugin/marketplace.json".to_owned(),
            name: ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
            description:
                "Official ZCode plugins marketplace: built-in and community plugins for ZCode."
                    .to_owned(),
            plugin_count: 0,
            last_updated: None,
        },
        DefaultPluginMarketplace {
            id: CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
            source: "anthropics/claude-plugins-official".to_owned(),
            name: CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned(),
            description: "Directory of popular Claude Code extensions including development tools, productivity plugins, and MCP integrations".to_owned(),
            // Only the official catalog source is built in, no remote manifest snapshot is
            // packaged; the count is unknown before the first refresh.
            plugin_count: 0,
            last_updated: None,
        },
    ]
}

/// The default marketplaces filtered by the official service switches: official sources only
/// join while the marketplace switch is on; local built-in plugins and personal sources are not
/// affected. The agent process gets the switches from the desktop's environment projection or
/// the CLI's manual `ZCODIUM_ENABLE_OFFICIAL_*`.
pub fn resolve_default_plugin_marketplaces() -> Vec<DefaultPluginMarketplace> {
    default_plugin_marketplaces()
        .into_iter()
        .filter(|marketplace| {
            marketplace.id != ZCODE_OFFICIAL_PLUGIN_MARKETPLACE_ID
                || is_official_service_enabled(OfficialServiceKey::Marketplace)
        })
        .collect()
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

    #[test]
    fn official_marketplace_needs_the_switch() {
        // The process switches are off by default in tests.
        let ids: Vec<String> = resolve_default_plugin_marketplaces()
            .into_iter()
            .map(|marketplace| marketplace.id)
            .collect();
        assert!(ids.contains(&CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE_ID.to_owned()));
        assert_eq!(default_plugin_marketplaces().len(), 2);
        assert!(is_public_store_marketplace_id("zcode-plugins-official"));
        assert!(!is_public_store_marketplace_id("claude-plugins-official"));
        assert!(DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS.contains(&"visualize@zcode-plugins-official"));
    }
}
