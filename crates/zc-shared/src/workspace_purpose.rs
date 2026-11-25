//! Port of `packages/shared/src/workspacePurpose.ts`: the display category of a workspace.

use serde::{Deserialize, Serialize};

/// The display category of a workspace held by the app; it takes no part in the identity of a
/// workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspacePurpose {
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"conversation"`
    #[serde(rename = "conversation")]
    Conversation,
}

impl WorkspacePurpose {
    /// The purpose as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkspacePurpose::Project => "project",
            WorkspacePurpose::Conversation => "conversation",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn wire_names_match_serde() {
        for purpose in [WorkspacePurpose::Project, WorkspacePurpose::Conversation] {
            let value = serde_json::to_value(purpose).expect("a unit variant serializes");
            assert_eq!(value, Value::String(purpose.as_str().to_owned()));
            let back: WorkspacePurpose =
                serde_json::from_value(value).expect("the wire name reads back");
            assert_eq!(back, purpose);
        }
    }

    #[test]
    fn unknown_purpose_is_rejected() {
        assert!(serde_json::from_value::<WorkspacePurpose>(json!("task")).is_err());
    }
}
