//! Port of `packages/shared/src/skills-types.ts`: the skill list shapes.

use serde::{Deserialize, Serialize};

/// Where a skill comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillScope {
    /// `"workspace"`
    Workspace,
    /// `"user"`
    User,
    /// `"plugin"`
    Plugin,
}

/// Registry metadata of a skill.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillMetadata {
    /// The registry slug.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    /// When it was published (epoch milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<i64>,
}

/// One skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    /// The skill id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The body.
    pub body: String,
    /// The path.
    pub path: String,
    /// The raw SKILL.md path found during discovery (not resolved with realpath). For a skill
    /// imported through a symlink, `path` is the realpath target and `sourcePath` points at the
    /// link itself under `~/.polybius/skills/<name>`; deleting must use it, so only the link is
    /// removed and the target stays. For ordinary skills it equals `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// Where the skill comes from.
    pub scope: SkillScope,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The source plugin name in plugin scope; empty in other scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The full id of the source plugin (`name@marketplace`) in plugin scope; old payloads may
    /// lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// Registry metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<SkillMetadata>,
}

/// Why user-scope skills are unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillsCapabilityUserScopeReason {
    /// `"desktop_only"`
    DesktopOnly,
}

/// What the skill list can do here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsCapability {
    /// Whether user-scope skills are available.
    pub user_scope_available: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_scope_reason: Option<SkillsCapabilityUserScopeReason>,
}

/// The severity of a skill diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillDiagnosticSeverity {
    /// `"warning"`
    Warning,
    /// `"error"`
    Error,
}

/// Kept in sync with `SkillDiagnosticCode` of zcode-cli; change
/// apps/zcode-cli/packages/contracts/src/skills/index.ts together with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillDiagnosticCode {
    /// `"skill_root_not_found"`
    SkillRootNotFound,
    /// `"skill_scan_failed"`
    SkillScanFailed,
    /// `"skill_read_failed"`
    SkillReadFailed,
    /// `"skill_missing_frontmatter"`
    SkillMissingFrontmatter,
    /// `"skill_invalid_frontmatter"`
    SkillInvalidFrontmatter,
    /// `"skill_missing_name"`
    SkillMissingName,
    /// `"skill_invalid_name"`
    SkillInvalidName,
    /// `"skill_missing_description"`
    SkillMissingDescription,
    /// `"skill_description_too_long"`
    SkillDescriptionTooLong,
    /// `"skill_unknown_frontmatter"`
    SkillUnknownFrontmatter,
    /// `"skill_duplicate_name"`
    SkillDuplicateName,
    /// `"skill_too_large"`
    SkillTooLarge,
    /// `"skill_not_found"`
    SkillNotFound,
}

/// A problem found while listing skills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDiagnostic {
    /// The code.
    pub code: SkillDiagnosticCode,
    /// The severity.
    pub severity: SkillDiagnosticSeverity,
    /// The message.
    pub message: String,
    /// The file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_name: Option<String>,
}

/// The skill list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsListResult {
    /// The skills.
    pub skills: Vec<SkillSummary>,
    /// The capability.
    pub capability: SkillsCapability,
    /// The diagnostics.
    pub diagnostics: Vec<SkillDiagnostic>,
}

/// The skill prompt of a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsPromptContext {
    /// The prompt text.
    pub prompt: String,
    /// The skills it activated.
    pub activated_skill_names: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn list_result_round_trips() {
        let value = json!({
            "skills": [{"id": "s", "name": "s", "description": "d", "body": "b", "path": "/s",
                "scope": "plugin", "enabled": true, "pluginId": "p@m",
                "metadata": {"slug": "s", "publishedAt": 1}}],
            "capability": {"userScopeAvailable": false, "userScopeReason": "desktop_only"},
            "diagnostics": [{"code": "skill_description_too_long", "severity": "warning",
                "message": "long"}]
        });
        let typed: SkillsListResult = serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
    }
}
