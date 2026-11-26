//! Port of `packages/shared/src/mcp-apps/schemas.ts`: the run-time validation of the
//! mcp-apps protocol.
//!
//! These schemas cover only ZCode's own projection / metadata shapes. The page / host `ui/*`
//! parameters are validated by the official SDK (`McpUi*Schema`) and not repeated here. The
//! types of the descriptor, CSP and relaxation shapes live in `contract.rs`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, enum_, literal, number, object, record, string, unknown};

use super::contract::{
    MCP_APPS_CONTENT_MAX_BYTES, MCP_APPS_RESOURCE_URI_MAX_CHARS,
    MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES, MCP_APPS_SURFACE_ID_MAX_CHARS,
    MCP_APPS_SURFACE_ID_PATTERN, MCP_APPS_WIDGET_META_MAX_BYTES, McpAppsDisplayMode, McpToolUiCsp,
};

/// The display modes.
pub fn mcp_apps_display_mode_schema() -> Schema {
    enum_(&["inline", "fullscreen", "pip"])
}

/// Who may call a tool.
pub fn mcp_apps_tool_visibility_schema() -> Schema {
    enum_(&["model", "app"])
}

/// A surface (panel) id.
pub fn mcp_apps_surface_id_schema() -> Schema {
    string()
        .min(1)
        .max(MCP_APPS_SURFACE_ID_MAX_CHARS)
        .regex(MCP_APPS_SURFACE_ID_PATTERN.clone())
}

/// The CSP domain lists of a tool UI.
pub fn mcp_tool_ui_csp_schema() -> Schema {
    object([
        ("connectDomains", array(string().min(1).max(512)).optional()),
        (
            "resourceDomains",
            array(string().min(1).max(512)).optional(),
        ),
        ("frameDomains", array(string().min(1).max(512)).optional()),
        ("baseUriDomains", array(string().min(1).max(512)).optional()),
    ])
    .strict()
}

/// The normalized shape of the resource-level `_meta["zcode/csp"]` (only keys that are true).
pub fn mcp_app_csp_relaxations_schema() -> Schema {
    object([
        ("unsafeEval", boolean().optional()),
        ("wasmUnsafeEval", boolean().optional()),
    ])
    .strict()
}

/// The UI descriptor of a tool.
pub fn mcp_tool_ui_descriptor_schema() -> Schema {
    object([
        (
            "resourceUri",
            string().min(1).max(MCP_APPS_RESOURCE_URI_MAX_CHARS),
        ),
        (
            "visibility",
            array(mcp_apps_tool_visibility_schema()).optional(),
        ),
        (
            "preferredDisplayMode",
            mcp_apps_display_mode_schema().optional(),
        ),
        ("csp", mcp_tool_ui_csp_schema().optional()),
        ("prefersBorder", boolean().optional()),
        ("surface", mcp_apps_surface_id_schema().optional()),
        ("showInline", boolean().optional()),
    ])
    .strict()
}

/// `display.ui`: the plugin UI metadata the agent projects into `ToolCallRow.display`. The
/// strict schemas of contracts and zcode-protocol-v4 both reuse it, so three hand-written
/// copies cannot drift.
pub fn mcp_tool_display_ui_schema() -> Schema {
    object([
        ("pluginId", string().min(1).max(256)),
        (
            "resourceUri",
            string().min(1).max(MCP_APPS_RESOURCE_URI_MAX_CHARS),
        ),
        (
            "preferredDisplayMode",
            mcp_apps_display_mode_schema().optional(),
        ),
        ("prefersBorder", boolean().optional()),
        ("csp", mcp_tool_ui_csp_schema().optional()),
        // The agent guarantees the UTF-8 byte limit; this max counts characters and is only a
        // backstop (characters never exceed bytes).
        (
            "structuredContent",
            string()
                .max(MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES)
                .optional(),
        ),
        (
            "widgetMeta",
            string().max(MCP_APPS_WIDGET_META_MAX_BYTES).optional(),
        ),
        (
            "content",
            string().max(MCP_APPS_CONTENT_MAX_BYTES).optional(),
        ),
        ("truncated", boolean().optional()),
        ("truncatedBytes", number().int().nonnegative().optional()),
        ("isError", literal(true).optional()),
        ("showInline", literal(true).optional()),
        // The owning surface; mcpToolDisplayUiPayloadSchema on the contracts side follows it.
        ("surface", mcp_apps_surface_id_schema().optional()),
    ])
    .strict()
}

/// The type of [`mcp_tool_display_ui_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpToolDisplayUi {
    /// The plugin.
    pub plugin_id: String,
    /// The UI resource.
    pub resource_uri: String,
    /// The preferred display mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_display_mode: Option<McpAppsDisplayMode>,
    /// Whether the UI prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The CSP domain lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolUiCsp>,
    /// The JSON text of the structured content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<String>,
    /// The JSON text of the widget metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget_meta: Option<String>,
    /// The JSON text of the original `content` array (at most 32 KiB); the page's tool-result
    /// uses it rather than the joined plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Whether fields were left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The sum of the UTF-8 bytes of the left-out fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_bytes: Option<u64>,
    /// The MCP result had `isError: true` (the call completed, the tool reported an error);
    /// the page's tool-result carries isError, and the panel does not replace the previous
    /// successful snapshot with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The tool forces itself inline (`openai/widgetShowCodexWidgetInline`); the card never
    /// goes into the folded area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
    /// The owning surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
}

/// A successful UI tool result of the current run; independent of the conversation
/// subscription and never used for history replay.
pub fn plugin_ui_tool_result_notification_schema() -> Schema {
    object([
        ("sessionId", string().min(1)),
        ("toolCallId", string().min(1)),
        ("serverName", string().min(1)),
        (
            "ui",
            mcp_tool_display_ui_schema().refine(
                |ui| ui.get("isError") != Some(&Value::Bool(true)),
                None::<&str>,
            ),
        ),
        ("input", record(string(), unknown()).optional()),
    ])
    .strict()
}

/// The type of [`plugin_ui_tool_result_notification_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiToolResultNotification {
    /// The session.
    pub session_id: String,
    /// The tool call.
    pub tool_call_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The UI metadata.
    pub ui: McpToolDisplayUi,
    /// The tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Map<String, Value>>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn display_ui_round_trips_and_is_strict() {
        let ui = json!({"pluginId": "p", "resourceUri": "ui://app", "preferredDisplayMode": "pip",
            "csp": {"connectDomains": ["https://a"]}, "truncatedBytes": 3, "isError": true,
            "surface": "side-1"});
        let parsed = mcp_tool_display_ui_schema().parse(&ui).expect("accepted");
        let typed: McpToolDisplayUi = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), ui);
        let mut bad = ui.clone();
        bad["isError"] = json!(false);
        assert!(!mcp_tool_display_ui_schema().safe_parse(&bad).success);
        let mut bad = ui;
        bad["surface"] = json!("-bad");
        assert!(!mcp_tool_display_ui_schema().safe_parse(&bad).success);
    }

    #[test]
    fn notifications_reject_error_results() {
        let notification = |is_error: bool| {
            let mut ui = json!({"pluginId": "p", "resourceUri": "ui://app"});
            if is_error {
                ui["isError"] = json!(true);
            }
            json!({"sessionId": "s", "toolCallId": "t", "serverName": "srv", "ui": ui})
        };
        assert!(
            plugin_ui_tool_result_notification_schema()
                .safe_parse(&notification(false))
                .success
        );
        assert!(
            !plugin_ui_tool_result_notification_schema()
                .safe_parse(&notification(true))
                .success
        );
        assert!(
            mcp_tool_ui_descriptor_schema()
                .safe_parse(&json!({"resourceUri": "ui://x", "visibility": ["app"]}))
                .success
        );
        assert!(
            !mcp_app_csp_relaxations_schema()
                .safe_parse(&json!({"unsafeEval": true, "other": 1}))
                .success
        );
    }
}
