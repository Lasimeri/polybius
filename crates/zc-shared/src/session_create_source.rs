//! Port of `packages/shared/src/sessionCreateSource.ts`: where a session is first created from.

use serde::{Deserialize, Serialize};

/// The entry point a session is first created from: a task group, the project page or an
/// ordinary conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionCreateSource {
    /// `"group"`
    #[serde(rename = "group")]
    Group,
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"session"`
    #[serde(rename = "session")]
    Session,
}

impl SessionCreateSource {
    /// The source as written on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            SessionCreateSource::Group => "group",
            SessionCreateSource::Project => "project",
            SessionCreateSource::Session => "session",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn wire_names_match_serde() {
        let sources = [
            SessionCreateSource::Group,
            SessionCreateSource::Project,
            SessionCreateSource::Session,
        ];
        for source in sources {
            let value = serde_json::to_value(source).expect("a unit variant serializes");
            assert_eq!(value, Value::String(source.as_str().to_owned()));
            let back: SessionCreateSource =
                serde_json::from_value(value).expect("the wire name reads back");
            assert_eq!(back, source);
        }
    }

    #[test]
    fn unknown_source_is_rejected() {
        assert!(serde_json::from_value::<SessionCreateSource>(json!("Group")).is_err());
    }
}
