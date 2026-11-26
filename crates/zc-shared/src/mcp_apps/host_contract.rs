//! Port of `packages/shared/src/mcp-apps/hostContract.ts`: the second half of the MCP Apps host
//! contract: the `ui/download-file` items, the tool-input / tool-result payloads, and the title
//! bar and style variables the host provides. `hostInfo`, `hostCapabilities` and `hostContext`
//! use the official SDK types (`McpUiHostCapabilities` / `McpUiHostContext`) and are not
//! defined again.
//!
//! Differences from the TypeScript:
//! - `structuredContent?: unknown` is `zc_json::Maybe<Value>`: an explicit `null` is data for
//!   the page and survives a round trip, an absent key stays absent.
//! - `Record<string, T>` is a key-order-preserving `serde_json::Map<String, Value>`.
//! - The numbers of the title bar are `f64` written the JavaScript way (`14`, never `14.0`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;

use crate::zcode_task_types_core::js_number;

/// The `resource` of an embedded-resource item (inline `text` or `blob`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsDownloadFileResource {
    /// The resource URI.
    pub uri: String,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Inline text content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Inline base64 content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

/// One item of `ui/download-file { contents }`: an MCP standard EmbeddedResource (inline text
/// or blob) or a ResourceLink (only a URI; the host fetches the content through `resources/read`
/// of the same plugin server).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum McpAppsDownloadFileItem {
    /// `type: "resource"`.
    #[serde(rename = "resource")]
    Resource {
        /// The embedded resource.
        resource: McpAppsDownloadFileResource,
    },
    /// `type: "resource_link"`.
    #[serde(rename = "resource_link", rename_all = "camelCase")]
    ResourceLink {
        /// The resource URI.
        uri: String,
        /// The file name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// The MIME type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
    },
}

/// The most items one `ui/download-file` may carry.
pub const MCP_APPS_DOWNLOAD_FILE_MAX_ITEMS: usize = 16;
/// The most decoded bytes one file of `ui/download-file` may have (the same 50 MiB as the
/// desktop `saveFile`).
pub const MCP_APPS_DOWNLOAD_FILE_MAX_BYTES: usize = 50 * 1024 * 1024;

/// An MCP content block (text / image / resource ...); the host only passes it on and does not
/// interpret blocks that are not text.
pub type McpAppsContentBlock = Map<String, Value>;

/// The payload of `ui/notifications/tool-input` (the same shape as the notification parameters
/// of the official SDK).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct McpAppsToolInputPayload {
    /// The tool arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Map<String, Value>>,
}

/// The payload of `ui/notifications/tool-result` (the same shape as the notification parameters
/// of the official SDK).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsToolResultPayload {
    /// The content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<McpAppsContentBlock>>,
    /// The structured content.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub structured_content: Maybe<Value>,
    /// Whether the call failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The result metadata (`_meta`).
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The header of the panel the host draws above the page viewport; given only in fullscreen
/// (hostContext allows additional keys).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsHostTitleBar {
    /// The height in CSS pixels.
    #[serde(with = "js_number")]
    pub height: f64,
    /// The left inset of the title bar.
    #[serde(with = "js_number")]
    pub left_inset: f64,
    /// The left inset of the page viewport.
    #[serde(with = "js_number")]
    pub viewport_left_inset: f64,
}

/// The MCP Apps standard style variables (the key names are those of the official
/// `McpUiStyleVariableKey`); the values are CSS text the page can use directly.
pub type McpAppsStyleVariables = Map<String, Value>;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn download_items_round_trip_with_the_tag_first() {
        let resource = json!({
            "type": "resource",
            "resource": {"uri": "file:///a.txt", "name": "a.txt", "mimeType": "text/plain", "text": "hi"}
        });
        let link = json!({"type": "resource_link", "uri": "ui://x/y", "mimeType": "image/png"});
        for value in [resource, link] {
            let typed: McpAppsDownloadFileItem =
                serde_json::from_value(value.clone()).expect("typed");
            let again = serde_json::to_value(&typed).expect("serializes");
            assert_eq!(
                zc_json::stringify::to_string(&again),
                zc_json::stringify::to_string(&value)
            );
        }
        assert!(
            serde_json::from_value::<McpAppsDownloadFileItem>(json!({"type": "other"})).is_err()
        );
    }

    #[test]
    fn tool_result_keeps_null_structured_content_and_the_meta_key() {
        let with_null = json!({"content": [{"type": "text", "text": "ok"}], "structuredContent": null, "isError": false, "_meta": {"k": 1}});
        let typed: McpAppsToolResultPayload =
            serde_json::from_value(with_null.clone()).expect("typed");
        assert_eq!(typed.structured_content, Maybe::Null);
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), with_null);

        let absent: McpAppsToolResultPayload = serde_json::from_value(json!({})).expect("typed");
        assert_eq!(absent.structured_content, Maybe::Absent);
        assert_eq!(
            serde_json::to_value(&absent).expect("serializes"),
            json!({})
        );
    }

    #[test]
    fn title_bar_writes_whole_numbers_without_a_fraction() {
        let bar = McpAppsHostTitleBar {
            height: 32.0,
            left_inset: 70.5,
            viewport_left_inset: 0.0,
        };
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(bar).expect("serializes")),
            r#"{"height":32,"leftInset":70.5,"viewportLeftInset":0}"#
        );
    }

    #[test]
    fn tool_input_arguments_are_optional() {
        let empty: McpAppsToolInputPayload = serde_json::from_value(json!({})).expect("typed");
        assert_eq!(empty.arguments, None);
        let given: McpAppsToolInputPayload =
            serde_json::from_value(json!({"arguments": {"b": 2, "a": 1}})).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&given).expect("serializes")),
            r#"{"arguments":{"b":2,"a":1}}"#
        );
    }

    #[test]
    fn limits_match_the_typescript() {
        assert_eq!(MCP_APPS_DOWNLOAD_FILE_MAX_ITEMS, 16);
        assert_eq!(MCP_APPS_DOWNLOAD_FILE_MAX_BYTES, 52_428_800);
    }
}
