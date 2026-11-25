//! Port of `packages/shared/src/attachment-source.ts`: the kinds of text material that travel as
//! file references.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_};

/// Text material passes only a file reference; a cross-device upload must not fall back to
/// injecting the full text automatically.
pub fn attachment_source_kind_schema() -> Schema {
    enum_(&["clipboard-text", "topic-history"])
}

/// The type inferred from [`attachment_source_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttachmentSourceKind {
    /// `"clipboard-text"`
    #[serde(rename = "clipboard-text")]
    ClipboardText,
    /// `"topic-history"`
    #[serde(rename = "topic-history")]
    TopicHistory,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_every_kind() {
        for (text, kind) in [
            ("clipboard-text", AttachmentSourceKind::ClipboardText),
            ("topic-history", AttachmentSourceKind::TopicHistory),
        ] {
            let parsed = attachment_source_kind_schema()
                .parse(&json!(text))
                .expect("a listed kind parses");
            let typed: AttachmentSourceKind =
                zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
            assert_eq!(typed, kind);
            assert_eq!(serde_json::to_value(typed).expect("serializes"), parsed);
        }
        assert!(
            !attachment_source_kind_schema()
                .safe_parse(&json!("file"))
                .success
        );
    }
}
