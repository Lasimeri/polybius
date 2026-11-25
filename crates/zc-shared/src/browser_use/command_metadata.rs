//! Port of `packages/shared/src/browser-use/command-metadata.ts`: viewport limits, command
//! methods, command context, error codes and page state of browser-use.
//!
//! The `as const` objects are structs held in constants; their numbers are whole CSS pixels
//! (`i64`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, boolean, enum_, number, object, string};

/// The CSS px bounds of the built-in free size and of the agent viewport API
/// (`BROWSER_VIEWPORT_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserViewportLimits {
    /// The smallest width.
    pub min_width: i64,
    /// The largest width.
    pub max_width: i64,
    /// The smallest height.
    pub min_height: i64,
    /// The largest height.
    pub max_height: i64,
}

/// The CSS px bounds shared by the built-in free size and the agent viewport API.
pub const BROWSER_VIEWPORT_LIMITS: BrowserViewportLimits = BrowserViewportLimits {
    min_width: 320,
    max_width: 3840,
    min_height: 320,
    max_height: 2160,
};

/// The fixed logical viewport of new pages the agent creates or opens; not a display preference
/// of the human browser.
pub const DEFAULT_AGENT_BROWSER_VIEWPORT: BrowserViewportSize = BrowserViewportSize {
    width: 1280,
    height: 720,
};

/// A viewport size.
pub fn browser_viewport_size_schema() -> Schema {
    object([
        ("width", number().int().positive()),
        ("height", number().int().positive()),
    ])
    .strict()
}

/// The type inferred from [`browser_viewport_size_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserViewportSize {
    /// The width in CSS px.
    pub width: i64,
    /// The height in CSS px.
    pub height: i64,
}

/// The input bounds of setViewportSize; the natural viewport can be larger than the canvas limit
/// of the free size.
pub fn browser_viewport_input_schema() -> Schema {
    browser_viewport_size_schema().extend([
        (
            "width",
            number()
                .int()
                .min(BROWSER_VIEWPORT_LIMITS.min_width)
                .max(BROWSER_VIEWPORT_LIMITS.max_width),
        ),
        (
            "height",
            number()
                .int()
                .min(BROWSER_VIEWPORT_LIMITS.min_height)
                .max(BROWSER_VIEWPORT_LIMITS.max_height),
        ),
    ])
}

/// The zoom options of the embedded browser, in menu order.
pub const BROWSER_VIEWPORT_ZOOM_OPTIONS: [&str; 7] =
    ["fit", "50", "75", "100", "125", "150", "200"];

/// One of [`BROWSER_VIEWPORT_ZOOM_OPTIONS`].
pub fn browser_viewport_zoom_schema() -> Schema {
    enum_(&BROWSER_VIEWPORT_ZOOM_OPTIONS)
}

/// The type inferred from [`browser_viewport_zoom_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserViewportZoom {
    /// `"fit"`
    #[serde(rename = "fit")]
    Fit,
    /// `"50"`
    #[serde(rename = "50")]
    Percent50,
    /// `"75"`
    #[serde(rename = "75")]
    Percent75,
    /// `"100"`
    #[serde(rename = "100")]
    Percent100,
    /// `"125"`
    #[serde(rename = "125")]
    Percent125,
    /// `"150"`
    #[serde(rename = "150")]
    Percent150,
    /// `"200"`
    #[serde(rename = "200")]
    Percent200,
}

/// The default zoom.
pub const DEFAULT_BROWSER_VIEWPORT_ZOOM: BrowserViewportZoom = BrowserViewportZoom::Fit;

/// The display preference of a Browser tab the human user opens; the agent viewport runtime
/// must neither read nor write it.
pub fn embedded_browser_viewport_preference_schema() -> Schema {
    object([
        ("mode", enum_(&["normal", "responsive"])),
        ("viewport", browser_viewport_input_schema()),
        ("zoom", browser_viewport_zoom_schema()),
    ])
    .strict()
}

/// The `mode` of an [`EmbeddedBrowserViewportPreference`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmbeddedBrowserViewportMode {
    /// `"normal"`
    Normal,
    /// `"responsive"`
    Responsive,
}

/// The type inferred from [`embedded_browser_viewport_preference_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddedBrowserViewportPreference {
    /// Normal or responsive.
    pub mode: EmbeddedBrowserViewportMode,
    /// The viewport.
    pub viewport: BrowserViewportSize,
    /// The zoom.
    pub zoom: BrowserViewportZoom,
}

/// The default display preference.
pub const DEFAULT_EMBEDDED_BROWSER_VIEWPORT_PREFERENCE: EmbeddedBrowserViewportPreference =
    EmbeddedBrowserViewportPreference {
        mode: EmbeddedBrowserViewportMode::Normal,
        viewport: BrowserViewportSize {
            width: 393,
            height: 852,
        },
        zoom: DEFAULT_BROWSER_VIEWPORT_ZOOM,
    };

/// The literal list of [`browser_command_method_schema`] (inline in the TypeScript).
const BROWSER_COMMAND_METHODS: [&str; 49] = [
    "navigate",
    "back",
    "forward",
    "reload",
    "snapshot",
    "click",
    "fill",
    "type",
    "press",
    "cuaKeypress",
    "scroll",
    "cuaScroll",
    "domCuaScroll",
    "hover",
    "select",
    "check",
    "drag",
    "cuaDrag",
    "screenshot",
    "getState",
    "elementInfo",
    "evaluate",
    "getDialog",
    "handleDialog",
    "waitFor",
    "playwright",
    "playwrightWaitForTimeout",
    "capabilities",
    "browserVisibilityGet",
    "browserVisibilitySet",
    "browserViewportSet",
    "browserViewportReset",
    "recordingStart",
    "recordingStatus",
    "recordingCancel",
    "activateTab",
    "newTab",
    "finalize",
    "finalizeTabs",
    "listUserTabs",
    "claimTab",
    "markDeliverable",
    "markHandoff",
    "nameSession",
    "turnEnded",
    "closeSession",
    "cancelRequest",
    "close",
    "list",
];

/// The unified command method set of browser-use; each `BrowserCommand` branch is told apart by
/// its `method`.
pub fn browser_command_method_schema() -> Schema {
    enum_(&BROWSER_COMMAND_METHODS)
}

/// The type inferred from [`browser_command_method_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserCommandMethod {
    /// `"navigate"`
    Navigate,
    /// `"back"`
    Back,
    /// `"forward"`
    Forward,
    /// `"reload"`
    Reload,
    /// `"snapshot"`
    Snapshot,
    /// `"click"`
    Click,
    /// `"fill"`
    Fill,
    /// `"type"`
    Type,
    /// `"press"`
    Press,
    /// `"cuaKeypress"`
    CuaKeypress,
    /// `"scroll"`
    Scroll,
    /// `"cuaScroll"`
    CuaScroll,
    /// `"domCuaScroll"`
    DomCuaScroll,
    /// `"hover"`
    Hover,
    /// `"select"`
    Select,
    /// `"check"`
    Check,
    /// `"drag"`
    Drag,
    /// `"cuaDrag"`
    CuaDrag,
    /// `"screenshot"`
    Screenshot,
    /// `"getState"`
    GetState,
    /// `"elementInfo"`
    ElementInfo,
    /// `"evaluate"`
    Evaluate,
    /// `"getDialog"`
    GetDialog,
    /// `"handleDialog"`
    HandleDialog,
    /// `"waitFor"`
    WaitFor,
    /// `"playwright"`
    Playwright,
    /// `"playwrightWaitForTimeout"`
    PlaywrightWaitForTimeout,
    /// `"capabilities"`
    Capabilities,
    /// `"browserVisibilityGet"`
    BrowserVisibilityGet,
    /// `"browserVisibilitySet"`
    BrowserVisibilitySet,
    /// `"browserViewportSet"`
    BrowserViewportSet,
    /// `"browserViewportReset"`
    BrowserViewportReset,
    /// `"recordingStart"`
    RecordingStart,
    /// `"recordingStatus"`
    RecordingStatus,
    /// `"recordingCancel"`
    RecordingCancel,
    /// `"activateTab"`
    ActivateTab,
    /// `"newTab"`
    NewTab,
    /// `"finalize"`
    Finalize,
    /// `"finalizeTabs"`
    FinalizeTabs,
    /// `"listUserTabs"`
    ListUserTabs,
    /// `"claimTab"`
    ClaimTab,
    /// `"markDeliverable"`
    MarkDeliverable,
    /// `"markHandoff"`
    MarkHandoff,
    /// `"nameSession"`
    NameSession,
    /// `"turnEnded"`
    TurnEnded,
    /// `"closeSession"`
    CloseSession,
    /// `"cancelRequest"`
    CancelRequest,
    /// `"close"`
    Close,
    /// `"list"`
    List,
}

/// The client mode; decides how boundaries are handled for desktop continuous and phone
/// replayable clients.
pub fn browser_client_mode_schema() -> Schema {
    enum_(&["desktop-continuous", "web-remote-replayable"])
}

/// The type inferred from [`browser_client_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserClientMode {
    /// `"desktop-continuous"`
    DesktopContinuous,
    /// `"web-remote-replayable"`
    WebRemoteReplayable,
}

/// The session context every command carries.
pub fn browser_command_context_schema() -> Schema {
    object([
        ("workspaceKey", string().min(1)),
        ("sessionId", string().min(1)),
        ("tabId", string().min(1).optional()),
        ("requestId", string().min(1)),
        ("clientMode", browser_client_mode_schema()),
    ])
    .strict()
}

/// The type inferred from [`browser_command_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandContext {
    /// `workspaceIdentity?.trim() || workspacePath`, for isolation and reuse of controlled tabs.
    pub workspace_key: String,
    /// The session.
    pub session_id: String,
    /// The controlled tab id; absent means the active controlled tab of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<String>,
    /// The request id.
    pub request_id: String,
    /// The client mode.
    pub client_mode: BrowserClientMode,
}

/// Structured error codes: no silent fallback, the model gets the exact reason of a failure.
pub fn browser_error_code_schema() -> Schema {
    enum_(&[
        "backend_unavailable",
        "capability_unsupported",
        "duplicate_request_id",
        "ref_not_found",
        "navigation_blocked",
        "timeout",
        "renderer_unreachable",
        "cancelled",
        "execution_error",
    ])
}

/// The type inferred from [`browser_error_code_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserErrorCode {
    /// `"backend_unavailable"`
    BackendUnavailable,
    /// `"capability_unsupported"`
    CapabilityUnsupported,
    /// `"duplicate_request_id"`
    DuplicateRequestId,
    /// `"ref_not_found"`
    RefNotFound,
    /// `"navigation_blocked"`
    NavigationBlocked,
    /// `"timeout"`
    Timeout,
    /// `"renderer_unreachable"`
    RendererUnreachable,
    /// `"cancelled"`
    Cancelled,
    /// `"execution_error"`
    ExecutionError,
}

/// The basic page state (getState, and after navigation).
pub fn browser_page_state_schema() -> Schema {
    object([
        ("url", string()),
        ("title", string()),
        ("canGoBack", boolean()),
        ("canGoForward", boolean()),
        ("scrollX", number().optional()),
        ("scrollY", number().optional()),
        ("viewportWidth", number().optional()),
        ("viewportHeight", number().optional()),
    ])
    .strict()
}

/// The type inferred from [`browser_page_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPageState {
    /// The page URL.
    pub url: String,
    /// The page title.
    pub title: String,
    /// Whether history can go back.
    pub can_go_back: bool,
    /// Whether history can go forward.
    pub can_go_forward: bool,
    /// The horizontal scroll offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_x: Option<f64>,
    /// The vertical scroll offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_y: Option<f64>,
    /// The viewport width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_width: Option<f64>,
    /// The viewport height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_height: Option<f64>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_method_and_zoom_matches_its_enum() {
        for method in BROWSER_COMMAND_METHODS {
            let parsed = browser_command_method_schema()
                .parse(&json!(method))
                .expect("listed method");
            let typed: BrowserCommandMethod =
                zc_schema::typed::from_value(parsed.clone()).expect("enum covers the method");
            assert_eq!(serde_json::to_value(typed).expect("serializes"), parsed);
        }
        for zoom in BROWSER_VIEWPORT_ZOOM_OPTIONS {
            let typed: BrowserViewportZoom =
                serde_json::from_value(json!(zoom)).expect("enum covers the zoom");
            assert_eq!(
                serde_json::to_value(typed).expect("serializes"),
                json!(zoom)
            );
        }
    }

    #[test]
    fn viewport_input_enforces_the_limits() {
        let schema = browser_viewport_input_schema();
        assert!(
            schema
                .safe_parse(&json!({"width": 320, "height": 2160}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"width": 319, "height": 400}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"width": 400, "height": 2161}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"width": 400.5, "height": 400}))
                .success
        );
        assert!(
            !schema
                .safe_parse(&json!({"width": 400, "height": 400, "x": 1}))
                .success
        );
        assert!(
            browser_viewport_size_schema()
                .safe_parse(&json!({"width": 5000, "height": 1}))
                .success
        );
    }

    #[test]
    fn preference_context_and_page_state_round_trip() {
        let preference =
            serde_json::to_value(DEFAULT_EMBEDDED_BROWSER_VIEWPORT_PREFERENCE).expect("serializes");
        assert_eq!(
            embedded_browser_viewport_preference_schema()
                .parse(&preference)
                .expect("the default is valid"),
            json!({"mode": "normal", "viewport": {"width": 393, "height": 852}, "zoom": "fit"})
        );
        let context = json!({
            "workspaceKey": "w", "sessionId": "s", "tabId": "t", "requestId": "r",
            "clientMode": "web-remote-replayable"
        });
        let parsed = browser_command_context_schema()
            .parse(&context)
            .expect("valid");
        let typed: BrowserCommandContext =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let state = json!({
            "url": "https://a", "title": "A", "canGoBack": false, "canGoForward": true,
            "scrollY": 12.5
        });
        let parsed = browser_page_state_schema().parse(&state).expect("valid");
        let typed: BrowserPageState = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let code: BrowserErrorCode = zc_schema::typed::from_value(
            browser_error_code_schema()
                .parse(&json!("ref_not_found"))
                .expect("valid"),
        )
        .expect("typed");
        assert_eq!(code, BrowserErrorCode::RefNotFound);
    }
}
