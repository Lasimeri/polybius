//! Port of `packages/shared/src/zcode-protocol-v4/attachment-ref.ts`: the reference to a
//! committed attachment.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, number, object, string};

use super::super::attachment_source::{AttachmentSourceKind, attachment_source_kind_schema};

/// Carries only the reference to committed content and its display metadata; the content itself
/// never enters a command or topic frame.
pub fn attachment_ref_schema() -> Schema {
    object([
        ("ref", string()),
        ("fileName", string()),
        ("mime", string()),
        ("bytes", number()),
        ("sourceKind", attachment_source_kind_schema().optional()),
        ("messageCount", number().int().nonnegative().optional()),
        ("previewRef", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`attachment_ref_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRef {
    /// The content reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The file name.
    pub file_name: String,
    /// The media type.
    pub mime: String,
    /// The size in bytes.
    pub bytes: f64,
    /// Where the text material came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<AttachmentSourceKind>,
    /// The number of messages in a topic history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_count: Option<u64>,
    /// The reference of a preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_ref: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_and_stays_strict() {
        let value = json!({
            "ref": "att_1", "fileName": "a.txt", "mime": "text/plain", "bytes": 12.5,
            "sourceKind": "topic-history", "messageCount": 3, "previewRef": "p"
        });
        let parsed = attachment_ref_schema().parse(&value).expect("valid");
        let typed: AttachmentRef = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut extra = value.clone();
        extra["content"] = json!("x");
        assert!(!attachment_ref_schema().safe_parse(&extra).success);
        let mut bad = value;
        bad["sourceKind"] = json!("file");
        assert!(!attachment_ref_schema().safe_parse(&bad).success);
    }
}
