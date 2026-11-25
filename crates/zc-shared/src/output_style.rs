//! Port of `packages/shared/src/output-style.ts`: output style records.

use serde::{Deserialize, Serialize};

/// An output style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStyle {
    /// The style id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The style prompt.
    pub content: String,
    /// Whether the style ships with the product.
    pub is_built_in: bool,
    /// Whether the style is enabled.
    pub enabled: bool,
    /// The file path, used to open the file in edit mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

/// The editable part of an output style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStyleConfig {
    /// The display name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The style prompt.
    pub content: String,
    /// Whether the style is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// The state of generating an output style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputStyleGenerationStatus {
    /// `"idle"`
    Idle,
    /// `"generating"`
    Generating,
    /// `"completed"`
    Completed,
    /// `"error"`
    Error,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn style_round_trips() {
        let value = json!({
            "id": "s", "name": "Short", "description": "d", "content": "c", "isBuiltIn": true,
            "enabled": false, "filePath": "/a.md"
        });
        let typed: OutputStyle = serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
        assert_eq!(
            serde_json::to_value(OutputStyleGenerationStatus::Generating).expect("serializes"),
            json!("generating")
        );
    }
}
