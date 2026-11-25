//! Port of `packages/shared/src/settings-source.ts`: where a settings directory comes from.

use serde::{Deserialize, Serialize};

/// The product whose directory layout a settings directory follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsDirectorySource {
    /// `"zcode"`
    Zcode,
    /// `"agents"`
    Agents,
    /// `"claude"`
    Claude,
}

/// Whether a settings directory belongs to the user or to a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsDirectoryScope {
    /// `"user"`
    User,
    /// `"project"`
    Project,
}

/// One located settings directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDirectoryLocation {
    /// The layout the directory follows.
    pub source: SettingsDirectorySource,
    /// User or project directory.
    pub scope: SettingsDirectoryScope,
    /// The absolute directory path.
    pub directory_path: String,
    /// The project the directory belongs to (project scope).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn location_round_trips_with_camel_case_keys() {
        let value = json!({
            "source": "agents",
            "scope": "project",
            "directoryPath": "/repo/.agents",
            "projectPath": "/repo"
        });
        let typed: SettingsDirectoryLocation =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(typed.source, SettingsDirectorySource::Agents);
        assert_eq!(typed.scope, SettingsDirectoryScope::Project);
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }
}
