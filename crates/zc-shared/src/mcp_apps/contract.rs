//! Port of `packages/shared/src/mcp-apps/contract.ts`: the MCP Apps protocol contract shared by
//! the agent, the host, the renderer and main: constants, tool UI metadata types, sandbox handles
//! and registration payloads.
//!
//! The page-to-host wire protocol (`ui/*` methods, handshake, version negotiation, JSON-RPC) is
//! defined by the official `@modelcontextprotocol/ext-apps`; only ZCode's own extension keys and
//! limits live here. Types and constants only; normalisation and schemas are in the other files
//! of this directory, exported through the index.
//!
//! Differences from the TypeScript:
//! - The regular expression constant is a `LazyLock<JsRegex>`; the `as const` records are
//!   structs held in constants.
//! - The port interfaces are traits; their optional methods return `None` by default (the
//!   TypeScript method is absent).
//! - `PluginSandboxRegisterResultPayload` (a union on `ok`) is an enum that crosses JSON as the
//!   flat TypeScript object.
//! - `McpAppInstance` (instance) and the resource MIME re-exports (resource_mime) come from
//!   files of another lane, coded against the names docs/PORTING.md section 3 predicts.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;

use super::super::errors::SharedError;
use super::instance::McpAppInstance;

/// The MCP extension identifier (spec "Extension Identifier"); equals `EXTENSION_ID` of the
/// official SDK.
pub const MCP_APPS_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";
/// The mimeType of UI resources (spec MUST); equals `RESOURCE_MIME_TYPE` of the official SDK.
pub const MCP_APPS_RESOURCE_MIME_TYPE: &str = "text/html;profile=mcp-app";
/// The deprecated flat key `_meta["ui/resourceUri"]`; the spec says hosts MUST accept it too;
/// equals `RESOURCE_URI_META_KEY` of the official SDK.
pub const MCP_APPS_LEGACY_RESOURCE_URI_META_KEY: &str = "ui/resourceUri";

/// The ui extension capability declared in the MCP client `initialize` (spec "Client (Host)
/// Capabilities").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppsClientCapability {
    /// The supported UI resource mimeTypes.
    pub mime_types: Vec<String>,
}

/// The return value of [`build_mcp_apps_client_capabilities`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAppsClientCapabilities {
    /// The extension capabilities by extension id.
    pub extensions: BTreeMap<String, McpAppsClientCapability>,
}

/// The capability fragment the agent announces to every MCP server; goes into
/// `capabilities.extensions` of the `Client` constructor.
pub fn build_mcp_apps_client_capabilities() -> McpAppsClientCapabilities {
    McpAppsClientCapabilities {
        extensions: BTreeMap::from([(
            MCP_APPS_EXTENSION_ID.to_owned(),
            McpAppsClientCapability {
                mime_types: vec![MCP_APPS_RESOURCE_MIME_TYPE.to_owned()],
            },
        )]),
    }
}

/// The host `hostInfo.name`; `hostInfo.version` is only for feature detection by pages and has
/// nothing to do with the app version.
pub const MCP_APPS_HOST_NAME: &str = "zcode";
/// The host `hostInfo.version`.
pub const MCP_APPS_HOST_VERSION: &str = "1";
/// The `ui/initialize` handshake timeout (counted from the port's arrival).
pub const MCP_APPS_HANDSHAKE_TIMEOUT_MS: i64 = 15_000;
/// How long unloading waits for `ui/resource-teardown`.
pub const MCP_APPS_TEARDOWN_TIMEOUT_MS: i64 = 500;

/// How a tool UI is displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpAppsDisplayMode {
    /// `"inline"`
    Inline,
    /// `"fullscreen"`
    Fullscreen,
    /// `"pip"`
    Pip,
}

/// Who may call a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpAppsToolVisibility {
    /// `"model"`
    Model,
    /// `"app"`
    App,
}

/// The default tool visibility.
pub const MCP_APPS_DEFAULT_TOOL_VISIBILITY: [McpAppsToolVisibility; 2] =
    [McpAppsToolVisibility::Model, McpAppsToolVisibility::App];

/// The resource-level CSP of MCP Apps (`McpUiResourceCsp`): four domain lists. The resource
/// `_meta` wins; the tool-level `_meta.ui.csp` is only a fallback when the resource declares
/// none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolUiCsp {
    /// `connect-src` domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_domains: Option<Vec<String>>,
    /// Resource domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_domains: Option<Vec<String>>,
    /// `frame-src` domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_domains: Option<Vec<String>>,
    /// `base-uri` domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_uri_domains: Option<Vec<String>>,
}

/// The resource-level `_meta["zcode/csp"]`: by default the host uses the spec block (only
/// 'self' 'unsafe-inline') and allows neither `'unsafe-eval'` nor `'wasm-unsafe-eval'`; a
/// resource that needs eval or WebAssembly declares it here. The host announces the supported
/// keys through `hostCapabilities.experimental["zcode/csp"].flags`.
pub const MCP_APPS_CSP_RELAXATION_META_KEY: &str = "zcode/csp";
/// The relaxation flags, in order.
pub const MCP_APPS_CSP_RELAXATION_FLAGS: [McpAppCspRelaxationFlag; 2] = [
    McpAppCspRelaxationFlag::UnsafeEval,
    McpAppCspRelaxationFlag::WasmUnsafeEval,
];

/// One of [`MCP_APPS_CSP_RELAXATION_FLAGS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpAppCspRelaxationFlag {
    /// `"unsafeEval"`
    UnsafeEval,
    /// `"wasmUnsafeEval"`
    WasmUnsafeEval,
}

/// The declared CSP relaxations (`Partial<Record<McpAppCspRelaxationFlag, boolean>>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppCspRelaxations {
    /// `unsafeEval`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsafe_eval: Option<bool>,
    /// `wasmUnsafeEval`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_unsafe_eval: Option<bool>,
}

/// The flags of the `zcode/csp` experimental capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAppsCspRelaxationFlags {
    /// The supported flags.
    pub flags: Vec<McpAppCspRelaxationFlag>,
}

/// The return value of [`build_mcp_apps_csp_experimental_capability`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAppsCspExperimentalCapability {
    /// `zcode/csp`
    #[serde(rename = "zcode/csp")]
    pub zcode_csp: McpAppsCspRelaxationFlags,
}

/// The experimental host capability that announces the supported CSP relaxations.
pub fn build_mcp_apps_csp_experimental_capability() -> McpAppsCspExperimentalCapability {
    McpAppsCspExperimentalCapability {
        zcode_csp: McpAppsCspRelaxationFlags {
            flags: MCP_APPS_CSP_RELAXATION_FLAGS.to_vec(),
        },
    }
}

/// The browser permissions a resource may declare (the four keys of the draft spec
/// `UIResourceMeta.permissions`), in normalisation order. Host: anything undeclared is denied;
/// camera, microphone and geolocation ask natively on first use, clipboardWrite is allowed as
/// declared.
pub const MCP_APPS_RESOURCE_PERMISSIONS: [McpAppsResourcePermission; 4] = [
    McpAppsResourcePermission::Camera,
    McpAppsResourcePermission::Microphone,
    McpAppsResourcePermission::Geolocation,
    McpAppsResourcePermission::ClipboardWrite,
];

/// One of [`MCP_APPS_RESOURCE_PERMISSIONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpAppsResourcePermission {
    /// `"camera"`
    Camera,
    /// `"microphone"`
    Microphone,
    /// `"geolocation"`
    Geolocation,
    /// `"clipboardWrite"`
    ClipboardWrite,
}

/// The Permissions Policy feature names of the plugin iframe `allow` per permission
/// (`MCP_APPS_IFRAME_ALLOW_TOKENS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpAppsIframeAllowTokens {
    /// `camera`
    pub camera: &'static str,
    /// `microphone`
    pub microphone: &'static str,
    /// `geolocation`
    pub geolocation: &'static str,
    /// `clipboardWrite`
    pub clipboard_write: &'static str,
}

impl McpAppsIframeAllowTokens {
    /// The token of one permission.
    pub fn get(&self, permission: McpAppsResourcePermission) -> &'static str {
        match permission {
            McpAppsResourcePermission::Camera => self.camera,
            McpAppsResourcePermission::Microphone => self.microphone,
            McpAppsResourcePermission::Geolocation => self.geolocation,
            McpAppsResourcePermission::ClipboardWrite => self.clipboard_write,
        }
    }
}

/// Spec permission key to the Permissions Policy feature name of the plugin iframe `allow`.
pub const MCP_APPS_IFRAME_ALLOW_TOKENS: McpAppsIframeAllowTokens = McpAppsIframeAllowTokens {
    camera: "camera",
    microphone: "microphone",
    geolocation: "geolocation",
    clipboard_write: "clipboard-write",
};

/// The same shape as `buildAllowAttribute` of the official SDK: `"camera; clipboard-write"`;
/// empty without declarations.
pub fn build_mcp_apps_iframe_allow(permissions: Option<&[McpAppsResourcePermission]>) -> String {
    let Some(permissions) = permissions.filter(|permissions| !permissions.is_empty()) else {
        return String::new();
    };
    MCP_APPS_RESOURCE_PERMISSIONS
        .iter()
        .filter(|key| permissions.contains(key))
        .map(|key| MCP_APPS_IFRAME_ALLOW_TOKENS.get(*key))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The `_meta` of a `ui://` HTML resource itself (the content item of `resources/read` wins).
/// `heightHint` and `minFrameHeight` are the initial and minimum height (px); with `showInline`
/// true the card always stays and never enters the folded area.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppResourceMeta {
    /// The CSP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolUiCsp>,
    /// The CSP relaxations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp_relaxations: Option<McpAppCspRelaxations>,
    /// The browser permissions declared by `_meta.ui.permissions` (the four spec keys; fixed
    /// order, no repeats).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<McpAppsResourcePermission>>,
    /// Whether the page prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The initial height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_hint: Option<f64>,
    /// The minimum height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_frame_height: Option<f64>,
    /// Whether the card always stays visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
}

/// The resource-level presentation that returns to the renderer with the sandbox handle; CSP and
/// relaxations take effect only in main and are not returned
/// (`Omit<McpAppResourceMeta, "csp" | "cspRelaxations">`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSandboxResourceMeta {
    /// The declared browser permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<McpAppsResourcePermission>>,
    /// Whether the page prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The initial height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_hint: Option<f64>,
    /// The minimum height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_frame_height: Option<f64>,
    /// Whether the card always stays visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
}

/// The UI description of a tool after normalising its `_meta`; absent as a whole when
/// `resourceUri` is invalid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolUiDescriptor {
    /// The `ui://` resource.
    pub resource_uri: String,
    /// Who may call the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Vec<McpAppsToolVisibility>>,
    /// The preferred display mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_display_mode: Option<McpAppsDisplayMode>,
    /// The tool-level CSP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolUiCsp>,
    /// Whether the page prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The panel id the tool result belongs to (manifest `ui.surfaces[].id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// The tool-level `openai/widgetShowCodexWidgetInline`: the card always stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
}

/// The longest `_meta.ui.surface` or manifest surface id (the same source as sandboxId: it may
/// enter a CSP host-source).
pub const MCP_APPS_SURFACE_ID_MAX_CHARS: usize = 128;
/// The character set of a surface id.
pub static MCP_APPS_SURFACE_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^[A-Za-z0-9][A-Za-z0-9_.-]*$", "")
        .expect("the surface id pattern is a valid expression")
});

/// The scheme of UI resources.
pub const MCP_APPS_UI_RESOURCE_SCHEME: &str = "ui://";
/// The longest resource URI.
pub const MCP_APPS_RESOURCE_URI_MAX_CHARS: usize = 2048;
/// The persisted limit (UTF-8 bytes of the JSON text) of `display.ui.structuredContent`. Over the
/// limit nothing is cut (half a JSON is meaningless): the field is dropped whole, `truncated:
/// true` and `truncatedBytes` record the dropped bytes; on the page `toolOutput` is null and
/// `toolResponseMetadata["zcode/truncated"] = { bytes }`, and tools/call can fetch it again.
pub const MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES: usize = 64 * 1024;
/// The persisted limit of `widgetMeta`.
pub const MCP_APPS_WIDGET_META_MAX_BYTES: usize = 16 * 1024;
/// The persisted limit of `content`.
pub const MCP_APPS_CONTENT_MAX_BYTES: usize = 32 * 1024;
/// The metadata key that reports a truncation.
pub const MCP_APPS_TRUNCATED_META_KEY: &str = "zcode/truncated";
/// The largest `ui://` HTML the host accepts. The single-file page of the official pdf-server
/// example (pdf.js inlined) is 4.3 MB and 4 MiB rejected it, so the limit is 16 MiB.
pub const MCP_APPS_HTML_MAX_BYTES: usize = 16 * 1024 * 1024;
/// The accepted HTML mimeTypes (the spec knows only the one with a profile; plain text/html is a
/// deliberately lenient superset).
pub const MCP_APPS_HTML_MIME_TYPES: [&str; 2] = [MCP_APPS_RESOURCE_MIME_TYPE, "text/html"];
/// The image blocks a page sends through ui/update-model-context and ui/message: three bitmap
/// types, at most 4 MiB each after decoding; anything else fails the whole request with -32602
/// `unsupported_content`.
pub const MCP_APPS_IMAGE_MIME_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];
/// The largest decoded image.
pub const MCP_APPS_IMAGE_MAX_BYTES: usize = 4 * 1024 * 1024;
pub use super::resource_mime::{
    MCP_APPS_UI_READ_RESOURCE_MAX_BYTES, MCP_APPS_UI_READ_RESOURCE_MIME_ALLOWLIST,
    is_mcp_apps_ui_read_resource_mime_allowed,
};

/// The keys of ZCode extensions in `hostCapabilities.experimental`. The zod of the official SDK
/// strips unknown capability keys outside the standard bits, so extensions always go into
/// experimental (the slot the spec reserves) and pages feature-detect by key.
pub const MCP_APPS_WIDGET_STATE_EXPERIMENTAL_KEY: &str = "zcode/widgetState";
/// The resource subscription extension key.
pub const MCP_APPS_RESOURCE_SUBSCRIBE_EXPERIMENTAL_KEY: &str = "zcode/resourceSubscribe";
/// The surface extension key.
pub const MCP_APPS_SURFACE_EXPERIMENTAL_KEY: &str = "zcode/surface";
/// The ZCode extension method `ui/set-widget-state { widgetState }` (MCP Apps has no
/// widgetState): the page hands its interface state to the host renderer's memory (not
/// persisted; a remount within the session restores it); the initial value arrives with the
/// handshake in the `zcode/widgetState` key of hostContext.
pub const MCP_APPS_SET_WIDGET_STATE_METHOD: &str = "ui/set-widget-state";
/// The hostContext key of the initial widget state.
pub const MCP_APPS_WIDGET_STATE_CONTEXT_KEY: &str = "zcode/widgetState";

/// The name of the single MessageChannel between the host renderer and the relay shell; raw
/// JSON-RPC runs on it (the official AppBridge and App).
pub const PLUGIN_SANDBOX_PORT_NAME: &str = "plugin-sandbox-rpc";

/// A message handler of a port.
pub type PluginSandboxMessageHandler = Box<dyn Fn(&Value) + Send + Sync>;

/// The minimal structural type of a MessagePort; the host renderer's transport and the relay
/// shell depend only on these members.
pub trait PluginSandboxTransportPort: Send + Sync {
    /// Posts a message.
    fn post_message(&self, message: Value);
    /// Sets or clears the message handler (`onmessage`).
    fn set_onmessage(&self, handler: Option<PluginSandboxMessageHandler>);
    /// Starts the port (optional in the TypeScript; a no-op by default).
    fn start(&self) {}
    /// Closes the port.
    fn close(&self);
}

/// The port event from main to the host renderer (transferred through the preload
/// `window.postMessage`).
#[derive(Clone)]
pub struct PluginSandboxPortsEvent {
    /// The sandbox.
    pub sandbox_id: String,
    /// The registration generation.
    pub init_id: i64,
    /// The port.
    pub port: Arc<dyn PluginSandboxTransportPort>,
}

impl std::fmt::Debug for PluginSandboxPortsEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginSandboxPortsEvent")
            .field("sandbox_id", &self.sandbox_id)
            .field("init_id", &self.init_id)
            .finish_non_exhaustive()
    }
}

/// A handler of port events.
pub type PluginSandboxPortsHandler = Box<dyn Fn(&PluginSandboxPortsEvent) + Send + Sync>;

/// The sandbox platform port available to the renderer, mounted as the optional field
/// `IPlatformService.pluginSandbox`; undefined on the web, and the UI falls back. Registering a
/// sandbox is not here: the host does it through parentPort, and the renderer only gets handles.
pub trait PluginSandboxPlatformPort: Send + Sync {
    /// The preload installed the restricted atomic move adapter of sandboxes.
    fn supports_retained_move(&self) -> Option<bool> {
        None
    }
    /// Host operations only; main checks owner and generation, then copies the current page
    /// content. `None` when the platform lacks it.
    fn copy_image(&self, _input: &PluginSandboxCaptureRequest) -> Option<Result<(), SharedError>> {
        None
    }
    /// Keeps reversible background execution only for the MCP guest of the given generation;
    /// does not change the throttling of the window or other pages. `None` when the platform
    /// lacks it.
    fn set_execution_active(
        &self,
        _sandbox_id: &str,
        _init_id: i64,
        _active: bool,
    ) -> Option<Result<(), SharedError>> {
        None
    }
    /// The webContents id of the host window; prepareSandbox uses it as the owner, and main
    /// checks it on will-attach.
    fn get_owner_web_contents_id(&self) -> Result<i64, SharedError>;
    /// Releases a sandbox. With an initId only the captured registration is released: a new
    /// page uses a new agent credential and sandboxId, the two IPC paths differ (host parentPort
    /// versus ipcMain), and a late old dispose must not kill the new registration.
    fn dispose_sandbox(&self, sandbox_id: &str, init_id: Option<i64>) -> Result<(), SharedError>;
    /// Consumes a user gesture of the sandbox.
    fn consume_user_gesture(&self, sandbox_id: &str) -> Result<bool, SharedError>;
    /// Subscribes to port events; returns the unsubscribe function.
    fn on_ports(&self, handler: PluginSandboxPortsHandler) -> Box<dyn FnOnce() + Send>;
}

/// A rectangle in page pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PluginSandboxCaptureRect {
    /// The left edge.
    pub x: f64,
    /// The top edge.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// A viewport size in page pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PluginSandboxViewportSize {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// A request to capture page content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSandboxCaptureRequest {
    /// The sandbox.
    pub sandbox_id: String,
    /// The registration generation.
    pub init_id: i64,
    /// The area to capture.
    pub capture_rect: PluginSandboxCaptureRect,
    /// The viewport size.
    pub viewport_size: PluginSandboxViewportSize,
}

/// The sandbox scope. Tool cards go by toolCallId, panels (manifest `ui.surfaces[]`) by
/// surfaceId; both map to one string scopeId for the idempotency key of the registry and the
/// widgetState routing, so main and host never learn the notion of a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum PluginUiScopeRef {
    /// `kind: "toolCall"`
    #[serde(rename = "toolCall")]
    ToolCall {
        /// The tool call.
        tool_call_id: String,
    },
    /// `kind: "surface"`
    #[serde(rename = "surface")]
    Surface {
        /// The panel.
        surface_id: String,
    },
}

/// `tool:<toolCallId>` or `surface:<surfaceId>`.
pub fn build_plugin_sandbox_scope_id(scope: &PluginUiScopeRef) -> String {
    match scope {
        PluginUiScopeRef::ToolCall { tool_call_id } => format!("tool:{tool_call_id}"),
        PluginUiScopeRef::Surface { surface_id } => format!("surface:{surface_id}"),
    }
}

/// The literal `contentKind: "gen-ui"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginSandboxContentKind {
    /// `"gen-ui"`
    #[default]
    #[serde(rename = "gen-ui")]
    GenUi,
}

/// The payload of the message by which the host registers sandbox content with main (the same
/// pattern as LocalMediaPreviewPathAuthorize*).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSandboxRegisterRequestPayload {
    /// The app instance.
    pub instance: McpAppInstance,
    /// The transport request id.
    pub request_id: String,
    /// Workspace isolation; older calls may omit it, a new host registration must carry the
    /// actual workspace scope through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The owner webContents.
    pub owner_web_contents_id: i64,
    /// The session.
    pub session_id: String,
    /// Gen UI has host provenance and never impersonates an MCP plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_kind: Option<PluginSandboxContentKind>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The runtime name of the MCP server the resource belongs to; the sandbox partition derives
    /// from it (pages of one server share one persistent storage).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// The result of [`build_plugin_sandbox_scope_id`].
    pub scope_id: String,
    /// The page HTML.
    pub html: String,
    /// The effective CSP: resource level first, tool level as fallback (merged by the host
    /// plugin-ui-bridge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolUiCsp>,
    /// The relaxations declared by the resource-level `_meta["zcode/csp"]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp_relaxations: Option<McpAppCspRelaxations>,
    /// The browser permissions the resource declares; main relaxes Permissions-Policy and the
    /// iframe allow by them and hands permission requests to the gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<McpAppsResourcePermission>>,
    /// Whether the page prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The resource-level size hint, returned to the renderer in the handle as is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_hint: Option<f64>,
    /// The minimum height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_frame_height: Option<f64>,
    /// The resource-level always-visible flag, returned in the handle's resourceMeta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
}

/// The registration input used inside the host: without the transport `requestId`
/// (`Omit<PluginSandboxRegisterRequestPayload, "requestId">`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSandboxRegisterInput {
    /// The app instance.
    pub instance: McpAppInstance,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The owner webContents.
    pub owner_web_contents_id: i64,
    /// The session.
    pub session_id: String,
    /// `"gen-ui"` for Gen UI content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_kind: Option<PluginSandboxContentKind>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The MCP server runtime name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// The scope id.
    pub scope_id: String,
    /// The page HTML.
    pub html: String,
    /// The effective CSP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolUiCsp>,
    /// The CSP relaxations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp_relaxations: Option<McpAppCspRelaxations>,
    /// The browser permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<McpAppsResourcePermission>>,
    /// Whether the page prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// The initial height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_hint: Option<f64>,
    /// The minimum height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_frame_height: Option<f64>,
    /// Whether the card always stays visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<bool>,
}

/// The handle of a registered sandbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSandboxHandle {
    /// The app instance.
    pub instance: McpAppInstance,
    /// The sandbox.
    pub sandbox_id: String,
    /// The registration generation.
    pub init_id: i64,
    /// The URL of the relay shell.
    pub shell_url: String,
    /// The session partition.
    pub partition: String,
    /// The resource-level presentation (prefersBorder, heightHint, minFrameHeight, showInline);
    /// omitted when the resource declares none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_meta: Option<PluginSandboxResourceMeta>,
}

/// The result of a registration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    try_from = "PluginSandboxRegisterResultWire",
    into = "PluginSandboxRegisterResultWire"
)]
pub enum PluginSandboxRegisterResultPayload {
    /// `{ requestId, ok: true, ...handle }`
    Ok {
        /// The transport request id.
        request_id: String,
        /// The handle.
        handle: PluginSandboxHandle,
    },
    /// `{ requestId, ok: false, error }`
    Err {
        /// The transport request id.
        request_id: String,
        /// The error message.
        error: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginSandboxRegisterResultWire {
    request_id: String,
    ok: bool,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    handle: Option<PluginSandboxHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl TryFrom<PluginSandboxRegisterResultWire> for PluginSandboxRegisterResultPayload {
    type Error = String;

    fn try_from(wire: PluginSandboxRegisterResultWire) -> Result<Self, Self::Error> {
        match (wire.ok, wire.handle, wire.error) {
            (true, Some(handle), _) => Ok(PluginSandboxRegisterResultPayload::Ok {
                request_id: wire.request_id,
                handle,
            }),
            (false, _, Some(error)) => Ok(PluginSandboxRegisterResultPayload::Err {
                request_id: wire.request_id,
                error,
            }),
            (true, None, _) => Err("a successful registration needs a sandbox handle".to_owned()),
            (false, _, None) => Err("a failed registration needs an error".to_owned()),
        }
    }
}

impl From<PluginSandboxRegisterResultPayload> for PluginSandboxRegisterResultWire {
    fn from(payload: PluginSandboxRegisterResultPayload) -> Self {
        match payload {
            PluginSandboxRegisterResultPayload::Ok { request_id, handle } => {
                PluginSandboxRegisterResultWire {
                    request_id,
                    ok: true,
                    handle: Some(handle),
                    error: None,
                }
            }
            PluginSandboxRegisterResultPayload::Err { request_id, error } => {
                PluginSandboxRegisterResultWire {
                    request_id,
                    ok: false,
                    handle: None,
                    error: Some(error),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From src/mcp-apps/contract.test.ts (the MIME cases belong to resource_mime.rs, the
    // normalisation cases to tool_meta.rs).
    #[test]
    fn identifiers_match_the_official_sdk() {
        assert_eq!(MCP_APPS_EXTENSION_ID, "io.modelcontextprotocol/ui");
        assert_eq!(MCP_APPS_RESOURCE_MIME_TYPE, "text/html;profile=mcp-app");
        assert_eq!(MCP_APPS_LEGACY_RESOURCE_URI_META_KEY, "ui/resourceUri");
    }

    #[test]
    fn builds_capabilities_and_iframe_allow() {
        assert_eq!(
            serde_json::to_value(build_mcp_apps_client_capabilities()).expect("serializes"),
            json!({"extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}}})
        );
        assert_eq!(
            serde_json::to_value(build_mcp_apps_csp_experimental_capability()).expect("ser"),
            json!({"zcode/csp": {"flags": ["unsafeEval", "wasmUnsafeEval"]}})
        );
        assert_eq!(
            build_mcp_apps_iframe_allow(Some(&[
                McpAppsResourcePermission::ClipboardWrite,
                McpAppsResourcePermission::Camera
            ])),
            "camera; clipboard-write"
        );
        assert_eq!(build_mcp_apps_iframe_allow(Some(&[])), "");
        assert_eq!(build_mcp_apps_iframe_allow(None), "");
    }

    #[test]
    fn scope_ids_and_surface_pattern() {
        assert_eq!(
            build_plugin_sandbox_scope_id(&PluginUiScopeRef::ToolCall {
                tool_call_id: "c1".to_owned()
            }),
            "tool:c1"
        );
        let scope: PluginUiScopeRef =
            serde_json::from_value(json!({"kind": "surface", "surfaceId": "s"})).expect("typed");
        assert_eq!(build_plugin_sandbox_scope_id(&scope), "surface:s");
        assert!(MCP_APPS_SURFACE_ID_PATTERN.is_match("panel.main-1"));
        assert!(!MCP_APPS_SURFACE_ID_PATTERN.is_match("-panel"));
    }

    #[test]
    fn failed_registration_round_trips() {
        let value = json!({"requestId": "r", "ok": false, "error": "boom"});
        let typed: PluginSandboxRegisterResultPayload =
            serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert!(
            serde_json::from_value::<PluginSandboxRegisterResultPayload>(
                json!({"requestId": "r", "ok": false})
            )
            .is_err()
        );
    }
}
