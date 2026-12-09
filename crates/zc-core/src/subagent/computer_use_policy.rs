//! Port of `apps/zcode-cli/packages/core/src/subagent/computer-use-policy.ts` (117 lines).
//!
//! Which tool names, server selectors and skills of a subagent's request belong to the
//! official Computer Use (CUA) plugin, so the subagent can refuse them.

use std::collections::BTreeSet;

use zc_contracts::interfaces::mcp_port::McpToolDescriptor;
use zc_contracts::plugins::index::PluginReferenceCatalog;
use zc_contracts::skills::index::{SkillMetadata, SkillSource};
use zc_shared::mcp::{
    ZCODE_CUA_OFFICIAL_MCP_NAMESPACE_NAME as ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME,
    ZCODE_CUA_OFFICIAL_PLUGIN_ID,
};

use crate::mcp::name::{to_mcp_tool_name, to_model_visible_mcp_name_part};
use crate::runtime::deps::resolve_path;

/// `SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE`.
pub const SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE: &str = "SUBAGENT_COMPUTER_USE_UNAVAILABLE";
/// `SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE`.
pub const SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE: &str =
    "Computer Use is not available in subagent";

const OFFICIAL_CUA_CANONICAL_PREFIX: &str = "mcp__computer-use__";
const OFFICIAL_CUA_ALIAS_PREFIX: &str = "mcp__computer_use__";

/// `OFFICIAL_CUA_SERVER_PARTS`.
fn official_cua_server_parts() -> [String; 3] {
    [
        "computer-use".to_string(),
        "computer_use".to_string(),
        to_model_visible_mcp_name_part(ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME),
    ]
}

/// `OfficialCuaPolicy`: the object `createOfficialCuaPolicy` returns, its closures' captured
/// sets held as private fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OfficialCuaPolicy {
    /// `serverNames`.
    pub server_names: BTreeSet<String>,
    tool_names: BTreeSet<String>,
    official_descriptor_count: usize,
    official_tool_prefixes: BTreeSet<String>,
    official_server_selector_parts: BTreeSet<String>,
    skill_qualified_names: BTreeSet<String>,
    skill_bare_names: BTreeSet<String>,
    official_root_path: Option<String>,
    official_plugin_name: Option<String>,
}

impl OfficialCuaPolicy {
    /// `isOfficialToolRequest`.
    pub fn is_official_tool_request(&self, name: &str) -> bool {
        let normalized = js_trim(name);
        if self.tool_names.contains(normalized) {
            return true;
        }
        // Without a startup snapshot of the parent's MCP only the namespace of an official
        // server can decide; once descriptors arrived, the exact tool set decides, so a
        // third-party tool of the same name is not taken for the official CUA.
        if self.official_descriptor_count > 0 || self.official_tool_prefixes.is_empty() {
            return false;
        }
        self.official_tool_prefixes.iter().any(|prefix| {
            normalized.starts_with(prefix.as_str()) && normalized.len() > prefix.len()
        })
    }

    /// `isOfficialServerSelector`.
    pub fn is_official_server_selector(&self, name: &str) -> bool {
        let normalized = js_trim(name);
        if self.server_names.is_empty() {
            return false;
        }
        let Some(rest) = normalized.strip_prefix("mcp__") else {
            return false;
        };
        if !normalized.ends_with("__*") {
            return false;
        }
        // `slice("mcp__".length, -"__*".length)`: empty when the two overlap.
        let server_part = rest.get(..rest.len().saturating_sub(3)).unwrap_or("");
        self.official_server_selector_parts.contains(server_part)
    }

    /// `isOfficialSkillRequest`: bare names are resolved against live skill metadata
    /// (`is_official_skill`), so a third-party skill of the same bare name is not refused.
    pub fn is_official_skill_request(&self, name: &str) -> bool {
        self.skill_qualified_names.contains(js_trim(name))
    }

    /// `isOfficialSkill`.
    pub fn is_official_skill(&self, metadata: &SkillMetadata) -> bool {
        if metadata.source != SkillSource::Plugin {
            return false;
        }
        let (Some(plugin_name), Some(root_path)) =
            (&self.official_plugin_name, &self.official_root_path)
        else {
            return false;
        };
        if plugin_name.is_empty() || root_path.is_empty() {
            return false;
        }
        if metadata.plugin_name.as_deref() != Some(plugin_name.as_str()) {
            return false;
        }
        if !is_path_within(root_path, &metadata.root_path) {
            return false;
        }
        match &metadata.qualified_name {
            Some(qualified_name) => self.skill_qualified_names.contains(qualified_name),
            None => self.skill_bare_names.contains(&metadata.name),
        }
    }
}

/// `createOfficialCuaPolicy`.
pub fn create_official_cua_policy(
    official_server_names: &BTreeSet<String>,
    descriptors: &[McpToolDescriptor],
    catalog: Option<&PluginReferenceCatalog>,
) -> OfficialCuaPolicy {
    let mut tool_names = BTreeSet::new();
    let mut official_descriptor_count = 0usize;
    for descriptor in descriptors {
        if !official_server_names.contains(&descriptor.server_name) {
            continue;
        }
        official_descriptor_count += 1;
        tool_names.insert(to_mcp_tool_name(descriptor));
        if descriptor.server_name == ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME {
            let suffix = to_model_visible_mcp_name_part(&descriptor.tool_name);
            tool_names.insert(format!("{OFFICIAL_CUA_CANONICAL_PREFIX}{suffix}"));
            tool_names.insert(format!("{OFFICIAL_CUA_ALIAS_PREFIX}{suffix}"));
        }
    }

    let mut official_tool_prefixes = BTreeSet::new();
    for server_name in official_server_names {
        official_tool_prefixes.insert(format!(
            "mcp__{}__",
            to_model_visible_mcp_name_part(server_name)
        ));
    }
    if official_server_names.contains(ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME) {
        official_tool_prefixes.insert(OFFICIAL_CUA_CANONICAL_PREFIX.to_string());
        official_tool_prefixes.insert(OFFICIAL_CUA_ALIAS_PREFIX.to_string());
    }

    let mut official_server_selector_parts = BTreeSet::new();
    for server_name in official_server_names {
        if server_name == ZCODE_CUA_OFFICIAL_MCP_SERVER_NAME {
            official_server_selector_parts.extend(official_cua_server_parts());
            continue;
        }
        official_server_selector_parts.insert(to_model_visible_mcp_name_part(server_name));
    }

    let official_plugin = catalog.and_then(|catalog| {
        catalog
            .plugins
            .iter()
            .find(|plugin| plugin.plugin_id == ZCODE_CUA_OFFICIAL_PLUGIN_ID)
    });
    let skill_qualified_names: BTreeSet<String> = official_plugin
        .map(|plugin| plugin.skill_qualified_names.iter().cloned().collect())
        .unwrap_or_default();
    // `name.slice(name.indexOf(":") + 1)`: the whole name when it holds no colon.
    let skill_bare_names = skill_qualified_names
        .iter()
        .map(|name| match name.find(':') {
            Some(index) => name[index + 1..].to_string(),
            None => name.clone(),
        })
        .filter(|name| !name.is_empty())
        .collect();

    OfficialCuaPolicy {
        server_names: official_server_names.clone(),
        tool_names,
        official_descriptor_count,
        official_tool_prefixes,
        official_server_selector_parts,
        skill_qualified_names,
        skill_bare_names,
        official_root_path: official_plugin.map(|plugin| plugin.root_path.clone()),
        official_plugin_name: official_plugin.map(|plugin| plugin.name.clone()),
    }
}

/// `isPathWithin`: `path.relative(root, candidate)` (POSIX, both resolved against the working
/// directory) is empty, or neither starts with `..` nor is absolute.
fn is_path_within(root_path: &str, candidate_path: &str) -> bool {
    let relative_path = posix_relative(
        &resolve_path(&[root_path]),
        &resolve_path(&[candidate_path]),
    );
    relative_path.is_empty()
        || (!relative_path.starts_with("..") && !relative_path.starts_with('/'))
}

/// `path.relative` of two resolved POSIX paths.
fn posix_relative(from: &str, to: &str) -> String {
    if from == to {
        return String::new();
    }
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<&str> = vec![".."; from_parts.len() - common];
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

/// `String.prototype.trim`: JS white space and line terminators.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OFFICIAL: &str = "plugin:computer-use:computer-use";
    const TOOLS: [&str; 9] = [
        "mcp__computer-use__click",
        "mcp__computer_use__click",
        "mcp__plugin_computer-use_computer-use__click",
        "  mcp__plugin_computer-use_computer-use__type  ",
        "mcp__computer-use__",
        "mcp__computer-use__other",
        "mcp__other__click",
        "mcp__my_cua__click",
        "mcp__my_cua__x",
    ];
    const SELECTORS: [&str; 8] = [
        "mcp__computer-use__*",
        "mcp__computer_use__*",
        "mcp__plugin_computer-use_computer-use__*",
        "mcp__my_cua__*",
        "mcp__other__*",
        " mcp__computer-use__* ",
        "mcp__computer-use__x",
        "computer-use__*",
    ];
    const SKILLS: [&str; 4] = [
        "computer-use:drive",
        "drive",
        " computer-use:drive ",
        "computer-use:other",
    ];

    fn catalog() -> PluginReferenceCatalog {
        let entry = |id: &str, name: &str, skills: Vec<&str>, root: &str| {
            json!({"pluginId": id, "name": name, "marketplace": "m", "enabled": true, "conflictingPluginIds": [],
                "skillQualifiedNames": skills, "mcpServerNames": [], "subagentNames": [], "rootPath": root})
        };
        serde_json::from_value(json!({"plugins": [
            entry("other@x", "other", vec!["other:drive"], "/p/other"),
            entry(ZCODE_CUA_OFFICIAL_PLUGIN_ID, "computer-use", vec!["computer-use:drive", "computer-use:", "bare"], "/p/cua"),
        ]}))
        .unwrap()
    }

    fn descriptor(server: &str, tool: &str) -> McpToolDescriptor {
        serde_json::from_value(json!({"serverName": server, "toolName": tool, "inputSchema": {}}))
            .unwrap()
    }

    fn meta(over: serde_json::Value) -> SkillMetadata {
        let mut value = json!({"name": "drive", "description": "d", "path": "/p/cua/skills/drive/SKILL.md",
            "directory": "/p/cua/skills/drive", "rootPath": "/p/cua/skills", "scope": "user", "source": "plugin",
            "pluginName": "computer-use", "safeToAutoLoad": false, "frontmatterKeys": []});
        for (key, field) in over.as_object().unwrap() {
            value[key] = field.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    type Row = (Vec<bool>, Vec<bool>, Vec<bool>, Vec<bool>);

    fn run(policy: &OfficialCuaPolicy) -> Row {
        let skills = [
            json!({}),
            json!({"qualifiedName": "computer-use:drive"}),
            json!({"qualifiedName": "computer-use:nope"}),
            json!({"name": "bare"}),
            json!({"name": "computer-use:"}),
            // The probe passes "user"; any source other than "plugin" takes the same branch.
            json!({"source": "zcode"}),
            json!({"pluginName": "other"}),
            json!({"rootPath": "/p/other"}),
            json!({"rootPath": "/p/cua"}),
            json!({"rootPath": "/p/cua/../cua/x"}),
            json!({"rootPath": "/p/cuax"}),
            json!({"rootPath": "/p/cua/..x"}),
        ];
        (
            TOOLS
                .iter()
                .map(|n| policy.is_official_tool_request(n))
                .collect(),
            SELECTORS
                .iter()
                .map(|n| policy.is_official_server_selector(n))
                .collect(),
            SKILLS
                .iter()
                .map(|n| policy.is_official_skill_request(n))
                .collect(),
            skills
                .into_iter()
                .map(|over| policy.is_official_skill(&meta(over)))
                .collect(),
        )
    }

    fn bits(text: &str) -> Vec<bool> {
        text.chars().map(|c| c == '1').collect()
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    // Every expected value is the output of lanes/t8/step13_probe.ts (1 = true).
    #[test]
    fn constants_match_the_original() {
        assert_eq!(
            SUBAGENT_COMPUTER_USE_UNAVAILABLE_CODE,
            "SUBAGENT_COMPUTER_USE_UNAVAILABLE"
        );
        assert_eq!(
            SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE,
            "Computer Use is not available in subagent"
        );
    }

    #[test]
    fn policies_match_the_original() {
        let empty = create_official_cua_policy(&BTreeSet::new(), &[], None);
        assert!(empty.server_names.is_empty());
        assert_eq!(
            run(&empty),
            (
                bits("000000000"),
                bits("00000000"),
                bits("0000"),
                bits("000000000000")
            )
        );

        let catalog = catalog();
        let both = names(&[OFFICIAL, "my cua"]);
        let nodesc = create_official_cua_policy(&both, &[], Some(&catalog));
        assert_eq!(nodesc.server_names, both);
        assert_eq!(
            run(&nodesc),
            (
                bits("111101011"),
                bits("11110100"),
                bits("1010"),
                bits("110100001100")
            )
        );

        let descriptors = [
            descriptor(OFFICIAL, "click"),
            descriptor("my cua", "x"),
            descriptor("other", "click"),
        ];
        let desc = create_official_cua_policy(&both, &descriptors, Some(&catalog));
        assert_eq!(
            run(&desc),
            (
                bits("111000001"),
                bits("11110100"),
                bits("1010"),
                bits("110100001100")
            )
        );

        let third = create_official_cua_policy(&names(&["my cua"]), &[], None);
        assert_eq!(third.server_names, names(&["my cua"]));
        assert_eq!(
            run(&third),
            (
                bits("000000011"),
                bits("00010000"),
                bits("0000"),
                bits("000000000000")
            )
        );
    }
}
