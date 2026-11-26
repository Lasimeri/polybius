//! Port of `packages/shared/src/conversation-share-tool-presentation.ts`: the public tool
//! presentation of a shared conversation.
//!
//! The share display schema is derived from the members of `toolResultDisplaySchema` at run
//! time, exactly like the TypeScript; the display itself stays a JSON value (it is any of those
//! derived members).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::JsRegex;
use zc_schema::Schema;
use zc_schema::schema::{Kind, array, object, string, union};

use crate::zcode_protocol_v4::tool_display::tool_result_display_schema;

// The public allow-list is derived from the strict members of the formal display; no second
// tool result protocol is invented.
const OMIT: [&str; 6] = [
    "outputPath",
    "input",
    "targetApp",
    "media",
    "ui",
    "permissionStatus",
];
// Workflow-only members keep the existing public workflow block; this carries the other final
// displays.
const PUBLIC_KINDS: [&str; 8] = [
    "bash_output",
    "file_diff",
    "local_agent_message",
    "task_stop",
    "task_output",
    "respond_to_coordinator",
    "mcp_tool",
    "cua",
];

/// The literal `kind` of a member of `toolResultDisplaySchema`.
fn member_kind(member: &Schema) -> Option<&str> {
    let kind = member.shape()?.iter().find(|(key, _)| key == "kind")?;
    match kind.1.kind() {
        Kind::Literal(values) => values.first().and_then(Value::as_str),
        _ => None,
    }
}

fn public_members() -> Vec<Schema> {
    tool_result_display_schema()
        .options()
        .unwrap_or(&[])
        .iter()
        .filter(|member| member_kind(member).is_some_and(|kind| PUBLIC_KINDS.contains(&kind)))
        .cloned()
        .collect()
}

/// The display union with the private fields removed.
pub fn share_tool_display_schema() -> Schema {
    union(
        public_members()
            .iter()
            .map(|member| {
                object(
                    member
                        .shape()
                        .unwrap_or(&[])
                        .iter()
                        .filter(|(key, _)| !OMIT.contains(&key.as_str()))
                        .cloned(),
                )
                .strict()
            })
            .collect(),
    )
}

static RESOURCE_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^share-artifact-[1-9]\d*$", "u").expect("the resource id pattern is valid")
});
static MIME_TYPE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"^image\/[a-z0-9.+-]+$", "iu").expect("the mime type pattern is valid")
});

/// The schema of [`ShareToolPresentationPayload`].
pub fn share_tool_presentation_payload_schema() -> Schema {
    object([
        ("display", share_tool_display_schema().optional()),
        ("agent_type", string().trim().min(1).max(256).optional()),
        ("app_name", string().trim().min(1).max(512).optional()),
        (
            "images",
            array(
                object([
                    ("resource_id", string().regex(RESOURCE_ID_PATTERN.clone())),
                    ("mime_type", string().regex(MIME_TYPE_PATTERN.clone())),
                ])
                .strict(),
            )
            .max(32)
            .optional(),
        ),
    ])
    .strict()
}

/// An image of a shared tool presentation, carried by the artifact channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareToolPresentationImage {
    /// The share artifact (`share-artifact-<n>`).
    pub resource_id: String,
    /// The image MIME type.
    pub mime_type: String,
}

/// The type of [`share_tool_presentation_payload_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareToolPresentationPayload {
    /// The public display (a member of [`share_tool_display_schema`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<Value>,
    /// The agent type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    /// The application name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    /// The images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<ShareToolPresentationImage>>,
}

/// The source may carry fields of the old protocol; only the public keys of the formal schema
/// are copied, and images go through the artifact channel. `None` when the value is not a
/// public display.
pub fn project_share_tool_display(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let kind = record.get("kind");
    let schema = tool_result_display_schema()
        .options()
        .unwrap_or(&[])
        .iter()
        .find(|member| {
            member_kind(member).is_some_and(|name| kind.and_then(Value::as_str) == Some(name))
        })
        .cloned()?;
    if !kind
        .and_then(Value::as_str)
        .is_some_and(|name| PUBLIC_KINDS.contains(&name))
    {
        return None;
    }
    let mut public_fields = Map::new();
    for (key, _) in schema.shape().unwrap_or(&[]) {
        if OMIT.contains(&key.as_str()) {
            continue;
        }
        if let Some(field) = record.get(key) {
            public_fields.insert(key.clone(), field.clone());
        }
    }
    share_tool_display_schema()
        .safe_parse(&Value::Object(public_fields))
        .data
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn payload_accepts_a_typed_tool_snapshot() {
        let payload =
            json!({"display": {"kind": "bash_output", "output": "hello", "truncated": false}});
        let parsed = share_tool_presentation_payload_schema()
            .parse(&payload)
            .expect("accepted");
        let typed: ShareToolPresentationPayload =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    // The payload half of test/conversationShareToolPresentation.test.ts (the block half belongs
    // to conversation_share_content.rs).
    #[test]
    fn rejects_output_paths_plugin_ui_and_raw_metadata() {
        let payloads = [
            json!({"display": {"kind": "bash_output", "output": "hello", "truncated": false,
                "outputPath": "/Users/dev/log"}}),
            json!({"raw": {}}),
            json!({"display": {"kind": "mcp_tool", "serverName": "example", "toolName": "test",
                "ui": {"resourceUri": "ui://app"}}}),
        ];
        for payload in payloads {
            assert!(
                !share_tool_presentation_payload_schema()
                    .safe_parse(&payload)
                    .success,
                "{payload}"
            );
        }
    }

    #[test]
    fn images_need_share_artifact_ids() {
        let schema = share_tool_presentation_payload_schema();
        assert!(schema
            .safe_parse(&json!({"images": [{"resource_id": "share-artifact-1", "mime_type": "image/PNG"}]}))
            .success);
        assert!(!schema
            .safe_parse(&json!({"images": [{"resource_id": "share-artifact-0", "mime_type": "image/png"}]}))
            .success);
    }

    #[test]
    fn projection_keeps_only_public_fields() {
        let projected = project_share_tool_display(&json!({
            "kind": "bash_output", "output": "hello", "truncated": false,
            "outputPath": "/Users/dev/log", "legacy": 1
        }))
        .expect("public");
        assert_eq!(projected.get("outputPath"), None);
        assert_eq!(projected.get("legacy"), None);
        assert_eq!(projected["output"], json!("hello"));
        assert_eq!(
            project_share_tool_display(&json!({"kind": "unknown"})),
            None
        );
        assert_eq!(project_share_tool_display(&json!([1])), None);
    }
}
