//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/browser-control.port.ts`: the
//! agent-side browser control port.
//!
//! The browser-client library turns every call of `agent.browsers.*` into a [`BrowserCommand`]
//! and executes it through this port; the implementation (ProtocolBrowserControlBroker)
//! translates it into the `interaction/browserExecute` reverse request of the ZCode protocol,
//! which the app executes (host -> main WebContentsView/CDP).
//!
//! Types: BrowserCommand and BrowserCommandResult have the same shape as the browser-use
//! contract of `@zcode/shared`. This file defines a structural mirror (it does not import
//! `@zcode/shared`, to avoid coupling the zod v3 of the agent contracts with the zod v4 of shared
//! across packages); the protocol boundary validates with shared's zod schemas at run time, and
//! round-trip tests keep both sides consistent.
//!
//! Differences from the TypeScript:
//! - Unions discriminated by `method`, `name`, `type` and `status` are internally tagged enums
//!   (the discriminator is the first key in every variant).
//! - Coordinates, sizes and scroll offsets (CSS pixels, fractional in a browser) are `f64`
//!   written the way JavaScript writes numbers; counts, generations and durations are `i64`.
//! - `signal` of the inputs is the `cancel` parameter of the port methods. Optional methods
//!   follow lane o4's rule (default `PortError::Unsupported`, [`BrowserControlPort::implements`]);
//!   the optional `forChildSession` returns `None` by default (absent).
//! - String and boolean records (`metadata`, `attributes`, `apiSupportOverrides`) are JSON maps.

use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_rt::CancelToken;

use super::session_port::PortError;
use crate::tracing::tracer::TraceContext;

/// Declares a string enum: one serde rename per variant.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }
    };
}

string_enum!(
    /// The backend family. Playwright is the Tab API layer, not a backend family.
    BrowserBackendType {
        Iab = "iab",
        Extension = "extension",
        Cdp = "cdp",
    }
);

/// One capability of a backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserCapabilityDescriptor {
    pub id: String,
    pub description: String,
}

/// The `capabilities` of a [`BrowserBackendDescriptor`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BrowserBackendCapabilities {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<Vec<BrowserCapabilityDescriptor>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<Vec<BrowserCapabilityDescriptor>>,
}

/// A backend that completed the handshake and is really reachable; `id` is the run-time
/// connection identity and cannot be replaced by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBackendDescriptor {
    pub id: String,
    pub generation: i64,
    #[serde(rename = "type")]
    pub type_: BrowserBackendType,
    pub name: String,
    pub capabilities: BrowserBackendCapabilities,
    /// API name -> supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_support_overrides: Option<Map<String, Value>>,
    /// Key -> string value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

/// The ZCode protocol uses a wrapped result; [`BrowserControlPort::list`] unwraps it and
/// returns `browsers` directly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserBackendListResult {
    pub browsers: Vec<BrowserBackendDescriptor>,
}

string_enum!(
    /// How the client drives the browser.
    BrowserClientMode {
        DesktopContinuous = "desktop-continuous",
        WebRemoteReplayable = "web-remote-replayable",
    }
);

string_enum!(
    /// Whether the session context is live or cached.
    BrowserSessionContextKind {
        Live = "live",
        Cached = "cached",
    }
);

/// The CSS px bounds of [`BROWSER_VIEWPORT_LIMITS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserViewportLimits {
    pub min_width: i64,
    pub max_width: i64,
    pub min_height: i64,
    pub max_height: i64,
}

/// The same CSS px bounds as the free-size viewport of the desktop app.
pub const BROWSER_VIEWPORT_LIMITS: BrowserViewportLimits = BrowserViewportLimits {
    min_width: 320,
    max_width: 3840,
    min_height: 320,
    max_height: 2160,
};

/// A viewport size in CSS px.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserViewportSize {
    #[serde(with = "crate::events::session_events::js_number")]
    pub width: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub height: f64,
}

/// The complete workspace and session isolation context of backend discovery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDiscoveryContext {
    pub request_id: String,
    pub workspace_key: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub client_mode: BrowserClientMode,
    pub session_context: BrowserSessionContextKind,
}

/// Execution needs one more thing than discovery: the exact run-time browser identity (extends
/// [`BrowserDiscoveryContext`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSessionContext {
    pub request_id: String,
    pub workspace_key: String,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub client_mode: BrowserClientMode,
    pub session_context: BrowserSessionContextKind,
    pub browser_id: String,
    pub browser_generation: i64,
}

string_enum!(
    /// The `method` of every [`BrowserCommand`].
    BrowserCommandMethod {
        Navigate = "navigate",
        Back = "back",
        Forward = "forward",
        Reload = "reload",
        Snapshot = "snapshot",
        Click = "click",
        Fill = "fill",
        Type = "type",
        Press = "press",
        CuaKeypress = "cuaKeypress",
        Scroll = "scroll",
        CuaScroll = "cuaScroll",
        DomCuaScroll = "domCuaScroll",
        Hover = "hover",
        Select = "select",
        Check = "check",
        Drag = "drag",
        CuaDrag = "cuaDrag",
        Screenshot = "screenshot",
        GetState = "getState",
        ElementInfo = "elementInfo",
        Evaluate = "evaluate",
        GetDialog = "getDialog",
        HandleDialog = "handleDialog",
        WaitFor = "waitFor",
        Playwright = "playwright",
        PlaywrightWaitForTimeout = "playwrightWaitForTimeout",
        Capabilities = "capabilities",
        BrowserVisibilityGet = "browserVisibilityGet",
        BrowserVisibilitySet = "browserVisibilitySet",
        BrowserViewportSet = "browserViewportSet",
        BrowserViewportReset = "browserViewportReset",
        RecordingStart = "recordingStart",
        RecordingStatus = "recordingStatus",
        RecordingCancel = "recordingCancel",
        ActivateTab = "activateTab",
        NewTab = "newTab",
        Finalize = "finalize",
        FinalizeTabs = "finalizeTabs",
        ListUserTabs = "listUserTabs",
        ClaimTab = "claimTab",
        MarkDeliverable = "markDeliverable",
        MarkHandoff = "markHandoff",
        NameSession = "nameSession",
        TurnEnded = "turnEnded",
        CloseSession = "closeSession",
        CancelRequest = "cancelRequest",
        Close = "close",
        List = "list",
    }
);

string_enum!(
    /// A mouse button.
    BrowserMouseButton {
        Left = "left",
        Right = "right",
        Middle = "middle",
    }
);

string_enum!(
    /// A keyboard modifier.
    BrowserKeyModifier {
        Alt = "Alt",
        Control = "Control",
        ControlOrMeta = "ControlOrMeta",
        Meta = "Meta",
        Shift = "Shift",
    }
);

pub type BrowserPlaywrightModifier = BrowserKeyModifier;

string_enum!(
    /// What a Playwright locator does.
    BrowserPlaywrightLocatorOperation {
        AllTextContents = "allTextContents",
        Click = "click",
        Count = "count",
        Dblclick = "dblclick",
        DownloadMedia = "downloadMedia",
        Evaluate = "evaluate",
        Fill = "fill",
        GetAttribute = "getAttribute",
        InnerText = "innerText",
        IsEnabled = "isEnabled",
        IsVisible = "isVisible",
        Press = "press",
        SelectOption = "selectOption",
        SetChecked = "setChecked",
        TextContent = "textContent",
        WaitFor = "waitFor",
    }
);

string_enum!(
    /// `"string" | "function"`: how an evaluated expression is written.
    BrowserExpressionKind {
        String = "string",
        Function = "function",
    }
);

string_enum!(
    /// `"load" | "domcontentloaded" | "networkidle"`.
    BrowserLoadState {
        Load = "load",
        Domcontentloaded = "domcontentloaded",
        Networkidle = "networkidle",
    }
);

string_enum!(
    /// `"load" | "domcontentloaded" | "networkidle" | "commit"`.
    BrowserWaitUntil {
        Load = "load",
        Domcontentloaded = "domcontentloaded",
        Networkidle = "networkidle",
        Commit = "commit",
    }
);

string_enum!(
    /// `"download" | "filechooser"`.
    BrowserWaitEvent {
        Download = "download",
        Filechooser = "filechooser",
    }
);

string_enum!(
    /// `"attached" | "detached" | "visible" | "hidden"`.
    BrowserElementState {
        Attached = "attached",
        Detached = "detached",
        Visible = "visible",
        Hidden = "hidden",
    }
);

/// One option to select by value, label or index.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BrowserSelectOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
}

/// A Playwright action, discriminated by `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all_fields = "camelCase")]
pub enum BrowserPlaywrightAction {
    #[serde(rename = "domSnapshot")]
    DomSnapshot,
    #[serde(rename = "elementInfo")]
    ElementInfo {
        #[serde(with = "crate::events::session_events::js_number")]
        x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_non_interactable: Option<bool>,
    },
    #[serde(rename = "elementScreenshot")]
    ElementScreenshot {
        #[serde(with = "crate::events::session_events::js_number")]
        x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_non_interactable: Option<bool>,
    },
    #[serde(rename = "evaluate")]
    Evaluate {
        expression: String,
        expression_kind: BrowserExpressionKind,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        arg: Maybe<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "waitForLoadState")]
    WaitForLoadState {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserLoadState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "waitForURL")]
    WaitForUrl {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_until: Option<BrowserWaitUntil>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "waitForEvent")]
    WaitForEvent {
        event: BrowserWaitEvent,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "downloadPath")]
    DownloadPath {
        download_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "fileChooserSetFiles")]
    FileChooserSetFiles {
        file_chooser_id: String,
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
    #[serde(rename = "locator")]
    Locator {
        selector: String,
        operation: BrowserPlaywrightLocatorOperation,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        value: Maybe<Value>,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        arg: Maybe<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expression: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expression_kind: Option<BrowserExpressionKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attribute: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replace: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        force: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserPlaywrightModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserElementState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selections: Option<Vec<BrowserSelectOption>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
    },
}

/// A point in CSS px.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserPoint {
    #[serde(with = "crate::events::session_events::js_number")]
    pub x: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub y: f64,
}

/// A rectangle in CSS px.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserRect {
    #[serde(with = "crate::events::session_events::js_number")]
    pub x: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub y: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub width: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub height: f64,
}

/// One scripted step of a recording, discriminated by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum BrowserRecordingAction {
    #[serde(rename = "wait")]
    Wait { duration_ms: i64 },
    #[serde(rename = "click")]
    Click {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        double_click: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "type")]
    Type {
        selector: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "hover")]
    Hover {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "move")]
    Move {
        #[serde(with = "crate::events::session_events::js_number")]
        x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "scroll")]
    Scroll {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        delta_x: Option<f64>,
        #[serde(with = "crate::events::session_events::js_number")]
        delta_y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "scrollTo")]
    ScrollTo {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "wheel")]
    Wheel {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        delta_x: Option<f64>,
        #[serde(with = "crate::events::session_events::js_number")]
        delta_y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        times: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interval_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "drag")]
    Drag {
        path: Vec<BrowserPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
    #[serde(rename = "waitFor")]
    WaitFor {
        selector: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserElementState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<i64>,
    },
}

/// How to record a video of the page.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<BrowserViewportSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jpeg_quality: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settle_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_cursor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<BrowserRecordingAction>>,
}

string_enum!(
    /// `"handoff" | "deliverable"`: how a kept tab is handed over.
    BrowserKeptTabStatus {
        Handoff = "handoff",
        Deliverable = "deliverable",
    }
);

/// One tab kept by `finalizeTabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserKeptTab {
    pub tab_id: String,
    pub status: BrowserKeptTabStatus,
}

/// One browser command, discriminated by `method`. `tabId` (optional) lets the agent object
/// model address a specific controlled tab (including tabs a human opened); by default the
/// command acts on the session's default view. Kept in step with the variants of
/// `browserCommandSchema` in `@zcode/shared`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all_fields = "camelCase")]
pub enum BrowserCommand {
    #[serde(rename = "navigate")]
    Navigate {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "back")]
    Back {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "forward")]
    Forward {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "reload")]
    Reload {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "snapshot")]
    Snapshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_elements: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_hidden: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "click")]
    Click {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        double_click: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "fill")]
    Fill {
        #[serde(rename = "ref")]
        ref_: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "type")]
    Type {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "press")]
    Press {
        key: String,
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "cuaKeypress")]
    CuaKeypress {
        keys: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "scroll")]
    Scroll {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "cuaScroll")]
    CuaScroll {
        #[serde(with = "crate::events::session_events::js_number")]
        x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        y: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        scroll_x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        scroll_y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "domCuaScroll")]
    DomCuaScroll {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
        #[serde(with = "crate::events::session_events::js_number")]
        scroll_x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        scroll_y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "hover")]
    Hover {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        x: Option<f64>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::events::session_events::js_number_opt"
        )]
        y: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "select")]
    Select {
        #[serde(rename = "ref")]
        ref_: String,
        values: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "check")]
    Check {
        #[serde(rename = "ref")]
        ref_: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "drag")]
    Drag {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<BrowserPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<BrowserPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "cuaDrag")]
    CuaDrag {
        path: Vec<BrowserPoint>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "screenshot")]
    Screenshot {
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        full_page: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clip: Option<BrowserRect>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "getState")]
    GetState {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "elementInfo")]
    ElementInfo {
        #[serde(with = "crate::events::session_events::js_number")]
        x: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "evaluate")]
    Evaluate {
        expression: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "getDialog")]
    GetDialog {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "handleDialog")]
    HandleDialog {
        accept: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt_text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "waitFor")]
    WaitFor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_gone: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "playwrightWaitForTimeout")]
    PlaywrightWaitForTimeout {
        timeout_ms: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "playwright")]
    Playwright {
        action: BrowserPlaywrightAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "capabilities")]
    Capabilities {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "browserVisibilityGet")]
    BrowserVisibilityGet,
    #[serde(rename = "browserVisibilitySet")]
    BrowserVisibilitySet { visible: bool },
    #[serde(rename = "browserViewportSet")]
    BrowserViewportSet {
        #[serde(with = "crate::events::session_events::js_number")]
        width: f64,
        #[serde(with = "crate::events::session_events::js_number")]
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "browserViewportReset")]
    BrowserViewportReset {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "recordingStart")]
    RecordingStart {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<BrowserRecordingOptions>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "recordingStatus")]
    RecordingStatus {
        recording_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "recordingCancel")]
    RecordingCancel {
        recording_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    #[serde(rename = "activateTab")]
    ActivateTab { tab_id: String },
    #[serde(rename = "newTab")]
    NewTab,
    #[serde(rename = "listUserTabs")]
    ListUserTabs,
    #[serde(rename = "claimTab")]
    ClaimTab { tab_id: String },
    #[serde(rename = "finalizeTabs")]
    FinalizeTabs { keep: Vec<BrowserKeptTab> },
    #[serde(rename = "markDeliverable")]
    MarkDeliverable { tab_id: String },
    #[serde(rename = "markHandoff")]
    MarkHandoff { tab_id: String },
    #[serde(rename = "nameSession")]
    NameSession { name: String },
    #[serde(rename = "finalize")]
    Finalize {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deliverable: Option<bool>,
    },
    #[serde(rename = "turnEnded")]
    TurnEnded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<String>,
    },
    /// `closeTabs`: close the tabs as well (including those already released back to this
    /// session). Only for sessions that never come back to claim them (dwf subagents).
    #[serde(rename = "closeSession")]
    CloseSession {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        close_tabs: Option<bool>,
    },
    #[serde(rename = "cancelRequest")]
    CancelRequest { request_id: String },
    /// `close`: closes the given controlled tab; handled in the manager layer.
    #[serde(rename = "close")]
    Close {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `list`: lists the summaries of every controlled tab under the current session window;
    /// the manager layer intercepts it and returns `tabs`.
    #[serde(rename = "list")]
    List,
}

string_enum!(
    /// Why a browser command failed.
    BrowserErrorCode {
        BackendUnavailable = "backend_unavailable",
        CapabilityUnsupported = "capability_unsupported",
        DuplicateRequestId = "duplicate_request_id",
        RefNotFound = "ref_not_found",
        NavigationBlocked = "navigation_blocked",
        Timeout = "timeout",
        RendererUnreachable = "renderer_unreachable",
        Cancelled = "cancelled",
        ExecutionError = "execution_error",
    }
);

/// The state of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPageState {
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub scroll_x: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub scroll_y: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub viewport_width: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub viewport_height: Option<f64>,
}

/// One element of a page snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshotElement {
    #[serde(rename = "ref")]
    pub ref_: String,
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub selector: String,
    pub xpath: String,
    pub rect: BrowserRect,
    pub in_viewport: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Map<String, Value>>,
}

/// One node of the DOM outline of a snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshotDomNode {
    pub tag: String,
    pub depth: i64,
    pub in_viewport: bool,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub ref_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Map<String, Value>>,
}

/// A page snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshot {
    pub url: String,
    pub title: String,
    pub elements: Vec<BrowserSnapshotElement>,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dom: Option<Vec<BrowserSnapshotDomNode>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dom_truncated: Option<bool>,
}

string_enum!(
    /// `"active" | "deliverable" | "handoff"`: the lifecycle of a controlled tab.
    BrowserTabLifecycle {
        Active = "active",
        Deliverable = "deliverable",
        Handoff = "handoff",
    }
);

/// The summary of a controlled tab (returned by the `list` command); kept in step with
/// `browserTabSummarySchema` of `@zcode/shared`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabSummary {
    pub tab_id: String,
    pub url: String,
    pub title: String,
    /// The guest's real current CSS viewport; must be returned in normal and free-size mode.
    pub viewport: BrowserViewportSize,
    /// The built-in browser tab that is visible or active right now; the agent prefers it to
    /// read the page the user is looking at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<BrowserTabLifecycle>,
}

/// A tab of the user's own browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserUserTabInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// The `browserUse: true` literal of [`BrowserResponseMeta`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BrowserUseFlag;

impl Serialize for BrowserUseFlag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for BrowserUseFlag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(BrowserUseFlag)
        } else {
            Err(D::Error::custom("browserUse must be true"))
        }
    }
}

string_enum!(
    /// `"active" | "deliverable" | "handoff" | "closed"`.
    BrowserResponseLifecycle {
        Active = "active",
        Deliverable = "deliverable",
        Handoff = "handoff",
        Closed = "closed",
    }
);

/// Which backend and tab answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserResponseMeta {
    pub browser_use: BrowserUseFlag,
    pub backend_type: BrowserBackendType,
    pub browser_id: String,
    pub browser_generation: i64,
    pub open_tab_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<BrowserResponseLifecycle>,
}

string_enum!(
    /// The kind of a JS dialog.
    BrowserDialogType {
        Alert = "alert",
        Confirm = "confirm",
        Prompt = "prompt",
        Beforeunload = "beforeunload",
    }
);

/// A JS dialog (returned by `getDialog`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDialog {
    #[serde(rename = "type")]
    pub type_: BrowserDialogType,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_prompt: Option<String>,
}

string_enum!(
    /// The `mimeType: "video/webm"` of a recording.
    BrowserRecordingMimeType {
        VideoWebm = "video/webm",
    }
);

/// The video a recording produced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingArtifact {
    pub path: String,
    pub mime_type: BrowserRecordingMimeType,
    #[serde(with = "crate::events::session_events::js_number")]
    pub width: f64,
    #[serde(with = "crate::events::session_events::js_number")]
    pub height: f64,
    pub fps: i64,
    pub duration_ms: i64,
    pub frame_count: i64,
}

string_enum!(
    /// The status of a recording job.
    BrowserRecordingStatus {
        Running = "running",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
);

string_enum!(
    /// The phase of a recording job.
    BrowserRecordingPhase {
        Preparing = "preparing",
        Capturing = "capturing",
        Finalizing = "finalizing",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
);

/// A recording job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingJob {
    pub id: String,
    pub status: BrowserRecordingStatus,
    pub phase: BrowserRecordingPhase,
    #[serde(with = "crate::events::session_events::js_number")]
    pub progress: f64,
    pub started_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<BrowserRecordingArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

string_enum!(
    /// The `mimeType: "image/png"` of a screenshot.
    BrowserImageMimeType {
        ImagePng = "image/png",
    }
);

/// The `image` of a [`BrowserCommandResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserImage {
    pub base64: String,
    pub mime_type: BrowserImageMimeType,
}

string_enum!(
    /// `"none" | "uncertain"`: whether a failed command may have had an effect.
    BrowserErrorSideEffect {
        None = "none",
        Uncertain = "uncertain",
    }
);

/// The `error` of a [`BrowserCommandResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandError {
    pub code: BrowserErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect: Option<BrowserErrorSideEffect>,
}

/// The result of one browser command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<BrowserPageState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<BrowserSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<BrowserImage>,
    /// Returned by `list`: the summaries of every controlled tab under the current session
    /// window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<BrowserTabSummary>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_tabs: Option<Vec<BrowserUserTabInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<BrowserTabSummary>,
    /// Returned by `evaluate`: the JSON-serializable result of the page expression.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub value: Maybe<Value>,
    /// Returned by `elementInfo`: the element at the coordinates (absent when nothing is hit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<BrowserSnapshotElement>,
    /// Returned by `getDialog`: the current JS dialog; `null` when there is none.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub dialog: Maybe<BrowserDialog>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<BrowserRecordingJob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<BrowserCommandError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BrowserResponseMeta>,
    pub elapsed_ms: i64,
}

/// What [`BrowserControlPort::execute`] runs (`signal` is the `cancel` parameter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserControlExecuteInput {
    /// The exact run-time backend id; the iab/extension/cdp family alone is not enough.
    pub browser_id: String,
    pub browser_generation: i64,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub command: BrowserCommand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_context: Option<TraceContext>,
}

/// The session a list or lifecycle call is about (`signal` is the `cancel` parameter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserControlListInput {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_context: Option<TraceContext>,
}

string_enum!(
    /// Who owns the tabs of a child session's browser requests: the child session itself (dwf
    /// subagents) or the parent session (core Agent subagents).
    BrowserChildSessionTabOwner {
        Child = "child",
        Parent = "parent",
    }
);

/// The `input` of [`BrowserControlPort::for_child_session`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserChildSessionInput {
    pub child_session_id: String,
    pub parent_session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_owner: Option<BrowserChildSessionTabOwner>,
}

/// The optional methods of [`BrowserControlPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserControlOptionalMethod {
    TurnEnded,
    CloseSession,
    ForChildSession,
}

/// The agent-side browser control port.
pub trait BrowserControlPort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: BrowserControlOptionalMethod) -> bool {
        let _ = method;
        false
    }

    /// Returns only backends that completed the handshake and are reachable from the current
    /// context; no forged stubs.
    fn list(
        &self,
        input: &BrowserControlListInput,
        cancel: &CancelToken,
    ) -> Result<Vec<BrowserBackendDescriptor>, PortError>;

    fn execute(
        &self,
        input: &BrowserControlExecuteInput,
        cancel: &CancelToken,
    ) -> Result<BrowserCommandResult, PortError>;

    /// Optional. At the end of a turn, cancels that turn's unfinished IAB requests; does not
    /// clear tabs across sessions.
    fn turn_ended(
        &self,
        input: &BrowserControlListInput,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        let _ = (input, cancel);
        Err(PortError::Unsupported {
            method: "turnEnded",
        })
    }

    /// Optional. When the session closes, releases the browser guest, pending requests and
    /// leases.
    fn close_session(
        &self,
        input: &BrowserControlListInput,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        let _ = (input, cancel);
        Err(PortError::Unsupported {
            method: "closeSession",
        })
    }

    /// Optional. Derives a port for a child session the client does not know: workspace and
    /// clientMode are resolved from the session of `parent_session_id`.
    ///
    /// - `tab_owner: child` (the default, dwf subagents): the tabs belong to the child
    ///   session's own sessionId; the derived port's close_session closes the tabs too and ends
    ///   the registration.
    /// - `tab_owner: parent` (core Agent subagents): the sessionId sent down is replaced by the
    ///   parent session, so the subagent shares the tabs of the current conversation (the
    ///   desktop opens the panel accordingly and tabs.list shows all of the conversation's
    ///   tabs); the derived port's turn_ended / close_session send no lifecycle to the desktop,
    ///   the tabs are left to the parent session's own lifecycle, and close_session only ends
    ///   the registration.
    ///
    /// Once the registration ends, the child session's requests are refused like those of a
    /// session that was never registered.
    ///
    /// `None` (absent) means the implementation does not check sessionIds against client
    /// sessions (such as the CLI's headless CDP), and child sessions use this port directly.
    /// See apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md, "Subagent
    /// sessions".
    fn for_child_session(
        &self,
        input: &BrowserChildSessionInput,
    ) -> Option<Arc<dyn BrowserControlPort>> {
        let _ = input;
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn commands_round_trip_with_their_method_tag() {
        let cases = [
            json!({ "method": "navigate", "url": "https://a", "tabId": "t1" }),
            json!({ "method": "click", "ref": "e3", "button": "right", "modifiers": ["ControlOrMeta"] }),
            json!({ "method": "cuaScroll", "x": 10.5, "y": 2, "scrollX": 0, "scrollY": 120 }),
            json!({ "method": "finalizeTabs", "keep": [{ "tabId": "t", "status": "handoff" }] }),
            json!({ "method": "list" }),
            json!({ "method": "playwright", "action": { "name": "locator", "selector": "#a", "operation": "selectOption", "selections": [{ "index": 1 }] } }),
            json!({ "method": "recordingStart", "options": { "fps": 30, "actions": [{ "type": "scroll", "deltaY": 300 }] } }),
        ];
        for value in cases {
            let command: BrowserCommand = serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&command).expect("writes"), value);
        }
    }

    #[test]
    fn results_keep_null_dialogs_and_the_browser_use_flag() {
        let value = json!({
            "ok": true,
            "dialog": null,
            "meta": {
                "browserUse": true,
                "backendType": "iab",
                "browserId": "b",
                "browserGeneration": 2,
                "openTabIds": ["t"]
            },
            "elapsedMs": 12
        });
        let result: BrowserCommandResult = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(result.dialog, Maybe::Null);
        assert_eq!(serde_json::to_value(&result).expect("writes"), value);
        let mut wrong = value;
        wrong["meta"]["browserUse"] = json!(false);
        assert!(serde_json::from_value::<BrowserCommandResult>(wrong).is_err());
        assert_eq!(BROWSER_VIEWPORT_LIMITS.max_width, 3840);
    }
}
