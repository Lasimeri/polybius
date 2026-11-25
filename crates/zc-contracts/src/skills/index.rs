//! Port of `apps/zcode-cli/packages/contracts/src/skills/index.ts`: skill contracts, the reusable
//! local instruction packs.
//!
//! `SkillOperationOptions.signal` is the `cancel` parameter of the [`SkillPort`] methods; the
//! options keep `context`.

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;

use crate::interfaces::session_port::PortError;
use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// Declares a string enum: one serde rename per variant and `as_str()`.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

string_enum!(
    /// Where a skill is installed.
    SkillScope {
        Project = "project",
        User = "user",
        System = "system",
        Admin = "admin",
    }
);

string_enum!(
    /// Which tree a skill comes from.
    SkillSource {
        Agents = "agents",
        Zcode = "zcode",
        Bundled = "bundled",
        Plugin = "plugin",
        Remote = "remote",
    }
);

string_enum!(
    /// How serious a skill diagnostic is.
    SkillDiagnosticSeverity {
        Warning = "warning",
        Error = "error",
    }
);

string_enum!(
    /// What a skill diagnostic is about.
    SkillDiagnosticCode {
        SkillRootNotFound = "skill_root_not_found",
        SkillScanFailed = "skill_scan_failed",
        SkillReadFailed = "skill_read_failed",
        SkillMissingFrontmatter = "skill_missing_frontmatter",
        SkillInvalidFrontmatter = "skill_invalid_frontmatter",
        SkillMissingName = "skill_missing_name",
        SkillInvalidName = "skill_invalid_name",
        SkillMissingDescription = "skill_missing_description",
        SkillDescriptionTooLong = "skill_description_too_long",
        SkillUnknownFrontmatter = "skill_unknown_frontmatter",
        SkillDuplicateName = "skill_duplicate_name",
        SkillTooLarge = "skill_too_large",
        SkillNotFound = "skill_not_found",
    }
);

/// A directory skills are discovered in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRoot {
    /// The directory qualifier of an additional directory capability; not a project identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    pub path: String,
    pub scope: SkillScope,
    pub source: SkillSource,
    pub priority: i64,
    /// The full id of the owning plugin; only for plugin roots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// How a skill may be invoked.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_implicit_invocation: Option<bool>,
}

/// What is known about a skill without reading its body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillMetadata {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The full id of the owning plugin; not set for skills that are not from a plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualified_name: Option<String>,
    pub path: String,
    pub directory: String,
    pub root_path: String,
    pub scope: SkillScope,
    pub source: SkillSource,
    pub safe_to_auto_load: bool,
    pub frontmatter_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<SkillPolicy>,
}

/// The minimal metadata that may cross boundaries in a Skill tool result; no body and no
/// description.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillTelemetryMetadata {
    /// The raw name of the skill actually resolved; not limited to plugin sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualified_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SkillSource>,
}

/// A problem found while discovering or loading skills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDiagnostic {
    pub code: SkillDiagnosticCode,
    pub severity: SkillDiagnosticSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_name: Option<String>,
}

/// The result of a discovery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLoadOutcome {
    pub skills: Vec<SkillMetadata>,
    pub diagnostics: Vec<SkillDiagnostic>,
    pub total_discovered: i64,
}

/// A loaded skill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillContent {
    pub metadata: SkillMetadata,
    pub content: String,
    pub base_directory: String,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub truncated: bool,
}

/// What [`SkillPort::discover_skills`] scans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDiscoverRequest {
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<SkillRoot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// What [`SkillPort::load_skill`] loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLoadRequest {
    pub name: String,
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<SkillRoot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// The `options` of the [`SkillPort`] methods.
#[derive(Clone, Default)]
pub struct SkillOperationOptions {
    pub context: Option<ExecutionContext>,
}

/// The skill boundary.
pub trait SkillPort: Send + Sync {
    fn discover_skills(
        &self,
        request: &SkillDiscoverRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillLoadOutcome, PortError>;

    fn load_skill(
        &self,
        request: &SkillLoadRequest,
        options: &SkillOperationOptions,
        cancel: &CancelToken,
    ) -> Result<SkillContent, PortError>;
}

/// The skill settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillConfig {
    pub enabled: bool,
    pub include_instructions: bool,
    pub metadata_budget: i64,
    pub roots: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn diagnostics_and_roots_cross_json() {
        let diagnostic = json!({
            "code": "skill_description_too_long",
            "severity": "warning",
            "message": "m",
            "skillName": "s"
        });
        let parsed: SkillDiagnostic = serde_json::from_value(diagnostic.clone()).expect("reads");
        assert_eq!(parsed.code, SkillDiagnosticCode::SkillDescriptionTooLong);
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), diagnostic);
        let root = json!({ "path": "/p", "scope": "admin", "source": "remote", "priority": 3 });
        let parsed: SkillRoot = serde_json::from_value(root.clone()).expect("reads");
        assert_eq!(parsed.source.as_str(), "remote");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), root);
    }
}
