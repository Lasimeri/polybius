//! Port of `packages/shared/src/platform.ts`: the cross-client platform contract: the payloads
//! of the renderer capabilities (notifications, browser views, editors, files, remote
//! connections, embedded browser permissions, window chrome) and [`IPlatformService`], the
//! operations that need the host environment (Electron main / Web server).
//!
//! Differences from the TypeScript:
//! - `IPlatformService` is a trait. Its `Promise`s are blocking calls returning
//!   `Result<T, SharedError>`; optional methods (`foo?()`) have default implementations that
//!   return `None` ("not provided by this platform"); optional properties are methods returning
//!   `Option<bool>`. Subscriptions take a boxed handler and return a disposer
//!   (`Box<dyn FnOnce() + Send>`), like `PluginSandboxPlatformPort`.
//! - `ArrayBuffer` / `Uint8Array` are `Vec<u8>`; `File` (`getPathForFile`) is the browser file
//!   object and is not representable here, so that method is left out of the trait.
//! - `DesktopCommandIds` is the enum [`DesktopCommandId`] plus the constant table
//!   [`DESKTOP_COMMAND_IDS`]; payloads defined by `Omit` / `Extract` are their own structs and
//!   enums.
//! - [`browser_preview_source_url`] and [`build_local_media_preview_url`] implement the URL
//!   operations they need (`zc-shared` does not depend on `zc-net`): the `zcode-html` path is
//!   split as the URL parser does for a non-special scheme, the file root is resolved with
//!   dot-segment removal, and the query is written with `application/x-www-form-urlencoded`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::browser_use::command_metadata::BrowserViewportSize;
use crate::cua_accessibility_settings::{
    CuaAccessibilitySettingsResult, OpenCuaPermissionOnboardingOptions,
    PrepareCuaHelperPermissionDragResult,
};
use crate::errors::SharedError;
use crate::mcp::{
    LoadCliMcpFromUserDirectoryRequest, LoadCliMcpFromUserDirectoryResult,
    MigrateLegacyCommonMcpRequest, MigrateLegacyCommonMcpResult, SaveCliMcpToUserDirectoryRequest,
};
use crate::mcp_apps::contract::PluginSandboxPlatformPort;
use crate::oauth::OAuthStateRegistration;
use crate::protocol::Locale;
use crate::remote_target::{RemoteTarget, WSLConnectOptions};
use crate::remote_workspace_connection::RemoteWorkspaceConnectTrigger;
use crate::web_remote_control::{
    WebRemoteControlAuthStateChange, WebRemoteControlContext,
    WebRemoteControlReconnectWorkspaceRequest, WebRemoteControlReconnectWorkspaceResult,
    WebRemoteControlStartOperationResult, WebRemoteControlStatus, WebRemoteControlWorkspaceTarget,
    form_encode,
};
use crate::workspace_purpose::WorkspacePurpose;

pub use crate::update::{
    PostUpdateReleaseNotesPayload, UpdateCheckResultPayload, UpdateStatePayload,
};

/// A disposer returned by a subscription.
pub type Disposer = Box<dyn FnOnce() + Send>;

/// A handler of a subscription with a payload.
pub type Handler<T> = Box<dyn Fn(&T) + Send + Sync>;

/// A handler of a subscription without payload.
pub type Signal = Box<dyn Fn() + Send + Sync>;

crate::wire_string_enum! {
    /// The state a task notification reports.
    pub enum TaskNotificationStatus {
        /// Completed.
        Completed = "completed",
        /// Failed.
        Failed = "failed",
        /// A permission request.
        PermissionRequest = "permission_request",
        /// An elicitation request.
        ElicitationRequest = "elicitation_request",
        /// A feedback update.
        FeedbackUpdate = "feedback_update",
    }
}

/// A system notification of a task (`TaskNotificationPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNotificationPayload {
    /// The task.
    pub task_id: String,
    /// The state.
    pub status: TaskNotificationStatus,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The title.
    pub title: String,
    /// The body.
    pub body: String,
}

/// Main delivers one browser-use operation that locates a real tab to its origin renderer
/// (`BrowserViewOperationPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewOperationPayload {
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The tab.
    pub tab_id: String,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
    /// The current model command opens, activates or changes the Browser layout; the renderer
    /// should rebuild its resize observation baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_resize_baseline: Option<bool>,
}

crate::wire_string_enum! {
    /// The residency of a browser tab (`BrowserTabResidencyState`).
    pub enum BrowserTabResidencyState {
        /// Live and visible.
        LiveVisible = "live-visible",
        /// Live in the background.
        LiveBackground = "live-background",
        /// About to be suspended.
        SuspendPending = "suspend-pending",
        /// Suspended.
        Suspended = "suspended",
        /// Being restored.
        Restoring = "restoring",
    }
}

/// Only for creating a residency restore guest that has not committed its first navigation
/// entry.
pub const BROWSER_VIEW_RESTORE_BOOTSTRAP_URL: &str = "zcode-browser-restore://pending";

/// The display facts of a tab shell reported by the renderer; windowId must be bound by main
/// to the trusted IPC sender (`BrowserViewResidencyReportPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewResidencyReportPayload {
    /// The tab.
    pub tab_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is visible.
    pub visible: bool,
    /// Whether it belongs to the current task.
    pub current_task: bool,
    /// Whether it is loading.
    pub loading: bool,
    /// The URL to restore.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub restore_url: zc_json::Maybe<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub title: zc_json::Maybe<String>,
    /// The favicon.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub favicon_url: zc_json::Maybe<String>,
}

crate::wire_string_enum! {
    /// The residency a transition moves a tab to.
    pub enum BrowserViewResidencyTarget {
        /// Live and visible.
        LiveVisible = "live-visible",
        /// Live in the background.
        LiveBackground = "live-background",
        /// Suspended.
        Suspended = "suspended",
        /// Being restored.
        Restoring = "restoring",
    }
}

/// A residency transition of a browser tab (`BrowserViewResidencyTransitionPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewResidencyTransitionPayload {
    /// The tab.
    pub tab_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
    /// The residency generation.
    pub generation: u64,
    /// The new residency.
    pub residency: BrowserViewResidencyTarget,
}

/// The owner scope of a browser tab (`BrowserViewCloseTabRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewCloseTabRequest {
    /// The tab.
    pub tab_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
}

/// The scheme of local media previews.
pub const LOCAL_MEDIA_PREVIEW_SCHEME: &str = "zcode-media";
/// The scheme of local HTML previews in the browser.
pub const BROWSER_LOCAL_PREVIEW_SCHEME: &str = "zcode-html";

/// Splits a URL into (before query, query with `?`, fragment with `#`).
fn split_query_fragment(url: &str) -> (&str, &str, &str) {
    let (before_fragment, fragment) = match url.find('#') {
        Some(at) => url.split_at(at),
        None => (url, ""),
    };
    let (before_query, query) = match before_fragment.find('?') {
        Some(at) => before_fragment.split_at(at),
        None => (before_fragment, ""),
    };
    (before_query, query, fragment)
}

/// `decodeURIComponent`: `None` where JavaScript throws a URIError (a malformed escape or
/// escapes that are not UTF-8).
fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Removes `.` and `..` segments from an absolute path (the URL path parser).
fn remove_dot_segments(path: &str) -> String {
    let mut output: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let last = segments.len().saturating_sub(1);
    for (index, segment) in segments.iter().enumerate() {
        match *segment {
            "." | "%2e" | "%2E" => {
                if index == last {
                    output.push("");
                }
            }
            ".." | ".%2e" | ".%2E" | "%2e." | "%2E." | "%2e%2e" | "%2E%2E" => {
                output.pop();
                if index == last {
                    output.push("");
                }
            }
            other => output.push(other),
        }
    }
    format!("/{}", output.join("/"))
}

/// Restores only the display / external open address; directory authorization and signature
/// checks are always done by main. Inputs that are not well-formed `zcode-html` URLs are
/// returned unchanged.
pub fn browser_preview_source_url(input: &str) -> String {
    let prefix = format!("{BROWSER_LOCAL_PREVIEW_SCHEME}:");
    let Some(rest) = input.strip_prefix(&prefix) else {
        return input.to_string();
    };
    let (before_query, query, fragment) = split_query_fragment(rest);
    // A non-special scheme: `//authority` then the path.
    let pathname = match before_query.strip_prefix("//") {
        Some(authority) => authority.find('/').map_or("", |at| &authority[at..]),
        None => before_query,
    };
    let mut parts = pathname.split('/');
    parts.next();
    let directory = parts.next().unwrap_or("");
    let segments: Vec<&str> = parts.collect();
    let Some(root) = decode_uri_component(directory) else {
        return input.to_string();
    };
    // The root must be a file URL without host whose path ends with "/".
    let Some(root_path) = root.strip_prefix("file://") else {
        return input.to_string();
    };
    if !root_path.starts_with('/') || !root_path.ends_with('/') || root_path.contains(['?', '#']) {
        return input.to_string();
    }
    let root_path = remove_dot_segments(root_path);
    let joined = segments.join("/");
    let source_path = if joined.starts_with('/') {
        remove_dot_segments(&joined)
    } else {
        remove_dot_segments(&format!("{root_path}{joined}"))
    };
    let root_href = format!("file://{root_path}");
    let source_href = format!("file://{source_path}");
    if !source_href.starts_with(&root_href) {
        return input.to_string();
    }
    format!("{source_href}{query}{fragment}")
}

/// The URL of a local media preview of `path`.
pub fn build_local_media_preview_url(path: &str) -> String {
    format!(
        "{LOCAL_MEDIA_PREVIEW_SCHEME}://local/preview?path={}",
        form_encode(path)
    )
}

crate::wire_string_enum! {
    /// Why a browser tab is closed by main.
    pub enum BrowserViewCloseTabReason {
        /// The tab is an orphan found during recovery.
        RecoveryOrphan = "recovery-orphan",
    }
}

/// The close notification from main to the renderer (`BrowserViewCloseTabNotification`).
///
/// The old payload only had tabId, so the renderer could only look in the side pane state of
/// the "currently active workspace"; when the user had switched to another workspace the
/// notification was silently dropped and the persisted state of the original workspace kept a
/// ghost tab that could not be closed. With the owner scope the renderer can locate the side
/// pane of that workspace directly and delete the tab in memory. The scope fields may be
/// absent: internal paths such as recovery-orphan have only tabId, and the renderer then falls
/// back to "current workspace only".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewCloseTabNotification {
    /// The tab.
    pub tab_id: String,
    /// The workspace key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_key: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<BrowserViewCloseTabReason>,
}

crate::wire_string_enum! {
    /// Who opened a browser tab.
    pub enum BrowserTabOrigin {
        /// The agent.
        Agent = "agent",
        /// The user.
        User = "user",
    }
}

/// The logical shell restored across restarts first; the renderer must not mount every guest
/// at once at the start (`BrowserViewRestoredTabShell`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewRestoredTabShell {
    /// The tab.
    pub tab_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
    /// Who opened it.
    pub origin: BrowserTabOrigin,
    /// The URL to restore.
    pub restore_url: Option<String>,
    /// The title.
    pub title: Option<String>,
    /// The favicon.
    pub favicon_url: Option<String>,
    /// When it was opened (milliseconds).
    pub opened_at: f64,
    /// When it was last selected (milliseconds).
    pub last_selected_at: Option<f64>,
}

/// A request to restore the tabs of a scope (`BrowserViewRestoreTabsRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewRestoreTabsRequest {
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Main delivers an Agent viewport change to the origin renderer of the target tab
/// (`BrowserViewViewportChangedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserViewViewportChangedPayload {
    /// The operation.
    #[serde(flatten)]
    pub operation: BrowserViewOperationPayload,
    /// The viewport; `null` restores the natural viewport.
    pub viewport: Option<BrowserViewportSize>,
}

// The old default budget of 1500ms is not enough to wait for consecutive stable frames on slow
// machines or background windows; main and the renderer share this default and the prepare
// payload carries the actual override, so the two deadlines do not drift again.
/// The default time to prepare a screenshot surface.
pub const BROWSER_SCREENSHOT_SURFACE_PREPARE_TIMEOUT_MS: u64 = 3_000;

crate::wire_string_enum! {
    /// The momentary requirement of the screenshot / recording handshake on the renderer
    /// preview scale; when absent the current preview of the user stays
    /// (`BrowserViewSurfaceScaleMode`).
    pub enum BrowserViewSurfaceScaleMode {
        /// The current scale.
        Current = "current",
        /// The real 100% surface.
        Unscaled = "unscaled",
    }
}

crate::wire_string_enum! {
    /// How the guest viewport is laid out for a screenshot.
    pub enum BrowserViewViewportMode {
        /// The natural viewport without metrics compensation.
        Natural = "natural",
        /// The emulated viewport.
        Emulated = "emulated",
    }
}

/// Main asks the owner renderer to prepare the compositing surface of a background guest
/// before a screenshot (`BrowserViewScreenshotSurfacePreparePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewScreenshotSurfacePreparePayload {
    /// The operation.
    #[serde(flatten)]
    pub operation: BrowserViewOperationPayload,
    /// The request.
    pub request_id: String,
    /// The web contents of the guest.
    pub web_contents_id: i64,
    /// The viewport.
    pub viewport: BrowserViewportSize,
    /// The natural viewport skips the guest layout compensation of metrics; when absent the
    /// original emulation stays (recordings included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport_mode: Option<BrowserViewViewportMode>,
    /// `unscaled` forces a real 100% surface only for the lease and never writes back the
    /// Fit / fixed scale of the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_scale_mode: Option<BrowserViewSurfaceScaleMode>,
    /// The prepare timeout main actually uses; an old payload without it makes the renderer
    /// fall back to the shared default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

/// The owner renderer confirms that both the logical viewport and the native preview surface
/// scale of the target guest are stable (`BrowserViewScreenshotSurfaceReadyPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewScreenshotSurfaceReadyPayload {
    /// The prepare payload.
    #[serde(flatten)]
    pub prepare: BrowserViewScreenshotSurfacePreparePayload,
    /// The surface scale.
    pub surface_scale: f64,
}

/// Main tells the owner renderer to release the temporary background screenshot surface
/// (`BrowserViewScreenshotSurfaceReleasePayload`: the prepare payload without viewport,
/// viewportMode, surfaceScaleMode and timeoutMs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewScreenshotSurfaceReleasePayload {
    /// The operation.
    #[serde(flatten)]
    pub operation: BrowserViewOperationPayload,
    /// The request.
    pub request_id: String,
    /// The web contents of the guest.
    pub web_contents_id: i64,
}

crate::wire_string_enum! {
    /// Why main refused to attach a browser guest (`BrowserGuestAttachRejectReason`).
    pub enum BrowserGuestAttachRejectReason {
        /// Not found.
        NotFound = "not-found",
        /// Destroyed.
        Destroyed = "destroyed",
        /// Not a webview.
        NotWebview = "not-webview",
        /// Closed.
        Closed = "closed",
        /// Another window.
        WindowMismatch = "window-mismatch",
        /// Another workspace.
        WorkspaceMismatch = "workspace-mismatch",
        /// Another session.
        SessionMismatch = "session-mismatch",
        /// Another remote session.
        RemoteSessionMismatch = "remote-session-mismatch",
        /// The tab is suspended.
        ResidencySuspended = "residency-suspended",
        /// The residency generation does not match.
        ResidencyGenerationMismatch = "residency-generation-mismatch",
    }
}

/// An attached guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserGuestAttached {
    /// Always true.
    pub ok: crate::zcode_protocol::index::True,
    /// The guest generation.
    pub guest_generation: u64,
}

/// A refused guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserGuestAttachRejected {
    /// Always false.
    pub ok: crate::zcode_protocol::index::False,
    /// Why.
    pub reason: BrowserGuestAttachRejectReason,
    /// Whether recovery was requested.
    pub recovery_requested: bool,
}

/// The binding result main returns after the renderer reports a guest; a refusal must not be
/// disguised as a ready timeout without answer (`BrowserGuestAttachResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BrowserGuestAttachResult {
    /// Attached.
    Attached(BrowserGuestAttached),
    /// Refused.
    Rejected(BrowserGuestAttachRejected),
}

/// An installed editor or terminal (`EditorInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorInfo {
    /// The editor id (e.g. "vscode", "zed", "terminal").
    pub id: String,
    /// The display name.
    pub name: String,
    /// The icon as a base64 data URL.
    pub icon_data_url: String,
}

/// An application the system registered for the current file type; the id is resolved only by
/// the host and never executed as a command (`FileApplicationInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileApplicationInfo {
    /// The application id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The icon as a data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_data_url: Option<String>,
    /// Whether it is the default application.
    pub is_default: bool,
}

crate::wire_string_enum! {
    /// Whether a path is a file or a directory.
    pub enum PathKind {
        /// A file.
        File = "file",
        /// A directory.
        Directory = "directory",
    }
}

/// The file an application is asked about (`FileApplicationTarget`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileApplicationTarget {
    /// The path.
    pub path: String,
    /// File or directory.
    pub path_kind: PathKind,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_target: Option<OpenInEditorRemoteTarget>,
}

/// The icon of an application (`ApplicationIconInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationIconInfo {
    /// The icon as a data URL.
    pub icon_data_url: String,
}

/// How an application is located for its icon (`ApplicationIconLocator`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ApplicationIconLocator {
    /// A macOS bundle id.
    #[serde(rename = "darwin-bundle-id")]
    DarwinBundleId {
        /// The bundle id.
        value: String,
    },
    /// A Windows executable path.
    #[serde(rename = "windows-executable-path")]
    WindowsExecutablePath {
        /// The path.
        value: String,
    },
    /// A Windows AUMID.
    #[serde(rename = "windows-aumid")]
    WindowsAumid {
        /// The AUMID.
        value: String,
    },
}

/// A request for an application icon (`ApplicationIconRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationIconRequest {
    /// The locators, tried in order.
    pub locators: Vec<ApplicationIconLocator>,
}

/// The connection identity of a remote target for opening an editor
/// (`OpenInEditorRemoteTarget`): no credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum OpenInEditorRemoteTarget {
    /// An SSH host.
    #[serde(rename = "ssh")]
    Ssh {
        /// The host.
        host: String,
        /// The port.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        /// The user name.
        username: String,
        /// The SSH config alias.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssh_config_alias: Option<String>,
    },
    /// A WSL distribution.
    #[serde(rename = "wsl")]
    Wsl {
        /// The distribution.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        distro: Option<String>,
        /// The user.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
    },
    /// A Docker container.
    #[serde(rename = "docker")]
    Docker {
        /// The container.
        container: String,
    },
}

/// The options of opening a path in an editor (`OpenInEditorOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInEditorOptions {
    /// The remote target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_target: Option<OpenInEditorRemoteTarget>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// File or directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_kind: Option<PathKind>,
}

/// A request to create a temporary text attachment (`CreateTempTextAttachmentRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTempTextAttachmentRequest {
    /// The text.
    pub text: String,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

crate::wire_string_enum! {
    /// The MIME type of a temporary text attachment (always `text/plain`).
    pub enum TextPlainMimeType {
        /// Plain text.
        TextPlain = "text/plain",
    }
}

/// A created temporary text attachment (`CreateTempTextAttachmentResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTempTextAttachmentResult {
    /// The file name.
    pub filename: String,
    /// The local path.
    pub local_path: String,
    /// Always `text/plain`.
    pub mime_type: TextPlainMimeType,
    /// The size in bytes.
    pub size_bytes: u64,
}

/// "Open as file" of a dwf artifact: writes the bytes of one version of an artifact as a copy
/// on the host machine (docs/dynamic-workflow/authoring.md "How the user sees them").
/// Terminology: artifact = output the script published for the user through `artifact.*`, not
/// `RunSettlement.artifact` of the engine (`MaterializeWorkflowArtifactFileRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializeWorkflowArtifactFileRequest {
    /// The run.
    pub run_id: String,
    /// The artifact.
    pub artifact_id: String,
    /// The version the bytes belong to; copies are kept in one directory per version.
    pub version: u64,
    /// The wanted file name (with the extension that decides which App opens it); the host
    /// cleans it again.
    pub file_name: String,
    /// The bytes.
    pub bytes: Vec<u8>,
}

/// The copy of an artifact (`MaterializeWorkflowArtifactFileResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializeWorkflowArtifactFileResult {
    /// The absolute path of the copy on the host machine.
    pub local_path: String,
}

/// What a save writes: the bytes, or a URL to download (`SaveFileRequest`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveFileRequest {
    /// The bytes.
    Data {
        /// The content.
        data: Vec<u8>,
        /// The suggested file name.
        suggested_name: String,
    },
    /// A URL whose content is saved.
    SourceUrl {
        /// The URL.
        source_url: String,
        /// The suggested file name.
        suggested_name: String,
    },
}

/// The result of a save (`SaveFileResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SaveFileResult {
    /// Whether the dialog was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canceled: Option<bool>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The written file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Whether it was saved.
    pub success: bool,
}

/// The result of printing the page to PDF (`PrintPageToPdfResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrintPageToPdfResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The PDF bytes; present on success.
    pub data: Option<Vec<u8>>,
    /// "print_in_progress" | "print_failed".
    pub error: Option<String>,
}

/// The connection identity of `target` for opening an editor; `None` for a server target.
pub fn create_open_in_editor_remote_target(
    target: &RemoteTarget,
) -> Option<OpenInEditorRemoteTarget> {
    let trimmed = |value: &Option<String>| {
        value
            .as_deref()
            .map(|text| text.trim_matches(zc_json::number::is_js_whitespace))
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    match target {
        // openInEditor only needs the connection identity of a VS Code Remote-SSH URI; the
        // password/privateKeyPassphrase credentials must not travel further through the
        // renderer/preload/main IPC.
        RemoteTarget::Ssh(ssh) => Some(OpenInEditorRemoteTarget::Ssh {
            host: ssh.host.clone(),
            port: ssh.port,
            username: ssh.username.clone(),
            ssh_config_alias: trimmed(&ssh.ssh_config_alias),
        }),
        RemoteTarget::Wsl(wsl) => Some(OpenInEditorRemoteTarget::Wsl {
            distro: wsl.distro.clone(),
            user: trimmed(&wsl.user),
        }),
        RemoteTarget::Docker(docker) => Some(OpenInEditorRemoteTarget::Docker {
            container: docker.container.clone(),
        }),
        RemoteTarget::Server(_) => None,
    }
}

/// A WSL distribution (`WSLDistro`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WSLDistro {
    /// The name.
    pub name: String,
    /// Whether it is the default.
    pub is_default: bool,
    /// The state.
    pub state: String,
    /// The WSL version (1 or 2); `null` when unknown.
    pub version: Option<u8>,
}

/// A Docker container (`DockerContainerInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerContainerInfo {
    /// The id.
    pub id: String,
    /// The image.
    pub image: String,
    /// The name.
    pub name: String,
    /// The state.
    pub state: String,
    /// The status text.
    pub status: String,
}

/// An alias of the SSH config (`SSHConfigAliasOption`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHConfigAliasOption {
    /// The alias.
    pub alias: String,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The private key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    /// The config file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The state of the development stdio tap proxy (`ZCodeStdioTapDevState`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeStdioTapDevState {
    /// Whether it is on.
    pub enabled: bool,
    /// Whether it is visible.
    pub visible: bool,
    /// The log directory.
    pub log_dir: String,
    /// The state file.
    pub state_path: String,
}

crate::wire_string_enum! {
    /// The title bar theme of the desktop (`DesktopTitleBarTheme`).
    pub enum DesktopTitleBarTheme {
        /// Light.
        Light = "light",
        /// Dark.
        Dark = "dark",
        /// Follow the system.
        System = "system",
    }
}

/// A screenshot of the window (`WindowScreenshotResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowScreenshotResult {
    /// The image in base64.
    pub data_base64: String,
    /// The file name.
    pub filename: String,
    /// The content type.
    pub content_type: String,
    /// The size in bytes.
    pub size: u64,
}

crate::wire_string_enum! {
    /// Why a Chrome browser data import failed (`ChromeBrowserDataImportError`).
    pub enum ChromeBrowserDataImportError {
        /// No profile was found.
        ChromeProfileNotFound = "chrome_profile_not_found",
        /// Several profiles match.
        ChromeProfileAmbiguous = "chrome_profile_ambiguous",
        /// Chrome was not found.
        ChromeExecutableNotFound = "chrome_executable_not_found",
        /// Access to the cookies was denied.
        ChromeCookieAccessDenied = "chrome_cookie_access_denied",
        /// Elevation is required.
        ChromeCookieElevationRequired = "chrome_cookie_elevation_required",
        /// Elevation was cancelled.
        ChromeCookieElevationCancelled = "chrome_cookie_elevation_cancelled",
        /// The helper failed verification.
        ChromeCookieHelperVerificationFailed = "chrome_cookie_helper_verification_failed",
        /// App-Bound decryption failed.
        ChromeCookieAppBoundDecryptionFailed = "chrome_cookie_app_bound_decryption_failed",
        /// The cookie protection is not supported.
        ChromeCookieProtectionUnsupported = "chrome_cookie_protection_unsupported",
        /// The profile is locked.
        ChromeProfileLocked = "chrome_profile_locked",
        /// Importing LocalStorage failed.
        ChromeLocalStorageImportFailed = "chrome_local_storage_import_failed",
        /// Import is not supported.
        ChromeImportNotSupported = "chrome_import_not_supported",
        /// The import is unavailable.
        ChromeBrowserDataImportUnavailable = "chrome_browser_data_import_unavailable",
        /// The import failed.
        ChromeDataImportFailed = "chrome_data_import_failed",
        /// The default profile was not found.
        ChromeDefaultProfileNotFound = "chrome_default_profile_not_found",
    }
}

/// The options of a Chrome browser data import (`ChromeBrowserDataImportOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeBrowserDataImportOptions {
    /// Windows App-Bound cookies may trigger UAC only after this explicit confirmation; never
    /// persisted as a global grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_elevated_chrome_decryption: Option<bool>,
}

/// The cookie counts of a Chrome import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChromeCookieImportCounts {
    /// Imported.
    pub imported: u64,
    /// Skipped.
    pub skipped: u64,
    /// Failed.
    pub failed: u64,
}

/// The LocalStorage counts of a Chrome import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeLocalStorageImportCounts {
    /// Origins imported.
    pub origins_imported: u64,
    /// Entries imported.
    pub entries_imported: u64,
    /// Origins skipped.
    pub origins_skipped: u64,
    /// Origins failed.
    pub origins_failed: u64,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ChromeBrowserDataImportError>,
}

/// A Chrome browser data import returns only counts and states; cookie / LocalStorage values
/// and decryption material never cross processes (`ChromeBrowserDataImportResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeBrowserDataImportResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The cookies.
    pub cookies: ChromeCookieImportCounts,
    /// LocalStorage.
    pub local_storage: ChromeLocalStorageImportCounts,
    /// Actionable problems of a partial success; never absolute profile paths or site data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<ChromeBrowserDataImportError>>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ChromeBrowserDataImportError>,
}

/// The result of clearing the embedded browser data (`EmbeddedBrowserDataClearResult`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EmbeddedBrowserDataClearResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The safe insets of the native window controls (`WindowControlsOverlayMetrics`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowControlsOverlayMetrics {
    /// The left padding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_padding_px: Option<f64>,
    /// The right padding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_padding_px: Option<f64>,
    /// The title bar height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_bar_height_px: Option<f64>,
}

/// The window controls overlay is ready (`WindowControlsOverlayReadyPayload`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowControlsOverlayReadyPayload {
    /// The zoom level.
    pub zoom_level: f64,
    /// The metrics.
    pub metrics: WindowControlsOverlayMetrics,
}

/// The zoom level of the desktop window (`DesktopZoomState`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopZoomState {
    /// The zoom level.
    pub zoom_level: f64,
}

/// The "close to tray" capability of the desktop (spec: docs/desktop/linux-close-to-tray.md).
/// On Linux it depends on whether the session DBus has a StatusNotifierWatcher (native on
/// KDE/XFCE, GNOME needs the AppIndicator extension); Windows is always supported; macOS/Web
/// never ask (`DesktopCloseToTrayCapability`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopCloseToTrayCapability {
    /// Whether close to tray is available.
    pub supported: bool,
    /// Whether this is a GNOME-like desktop without tray; the settings page adds the "install
    /// the AppIndicator extension" hint.
    pub gnome_like_without_tray: bool,
}

/// The chrome state of the desktop window (`DesktopWindowChromeState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWindowChromeState {
    /// Whether the window is maximized.
    pub is_maximized: bool,
    /// The local macOS major version; `null` off macOS or when it cannot be parsed.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub mac_os_major_version: zc_json::Maybe<u32>,
    /// Whether the system draws rounded corners natively.
    pub supports_native_rounded_corners: bool,
}

/// A remote service session (`RemoteServiceSession`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteServiceSession {
    /// The session.
    pub session_id: String,
}

crate::wire_string_enum! {
    /// The level of a remote connection log entry.
    pub enum RemoteConnectionLogLevel {
        /// Information.
        Info = "info",
        /// A warning.
        Warn = "warn",
        /// An error.
        Error = "error",
    }
}

/// One log entry of a remote connection (`RemoteConnectionRuntimeLog`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectionRuntimeLog {
    /// The label.
    pub label: String,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The level.
    pub level: RemoteConnectionLogLevel,
    /// The source.
    pub source: String,
    /// The message.
    pub message: String,
    /// The time.
    pub timestamp: String,
}

crate::wire_string_enum! {
    /// Why a remote session closed (always `host-exit`).
    pub enum RemoteSessionClosedReason {
        /// The host exited.
        HostExit = "host-exit",
    }
}

/// A remote session closed (`RemoteSessionClosedEvent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSessionClosedEvent {
    /// The session.
    pub session_id: String,
    /// Why.
    pub reason: RemoteSessionClosedReason,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The signal.
    pub signal: Option<String>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// true = the Source transport is still within its automatic recovery budget; the UI must
    /// not settle it as a final failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recoverable: Option<bool>,
    /// The recovery attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_attempt: Option<u64>,
    /// The recovery limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_limit: Option<u64>,
    /// Whether the recovery budget is exhausted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_budget_exhausted: Option<bool>,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// Whether a retry may help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

/// The logical session of a Source transport changed after an automatic reconnect
/// (`RemoteSessionReconnectedEvent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSessionReconnectedEvent {
    /// The old session.
    pub previous_session_id: String,
    /// The new session.
    pub session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
}

crate::wire_string_enum! {
    /// How the embedded browser opens a URL.
    pub enum EmbeddedBrowserOpenDisposition {
        /// The default.
        Default = "default",
        /// A foreground tab.
        ForegroundTab = "foreground-tab",
        /// A background tab.
        BackgroundTab = "background-tab",
        /// A new window.
        NewWindow = "new-window",
        /// Something else.
        Other = "other",
    }
}

/// The embedded browser asks to open a URL (`EmbeddedBrowserOpenUrlRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedBrowserOpenUrlRequest {
    /// The URL.
    pub url: String,
    /// How it opens.
    pub disposition: EmbeddedBrowserOpenDisposition,
    /// The owner of the browser-use tab that triggered the popup; older events lack it and the
    /// renderer stays compatible with the current scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_key: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_id: Option<String>,
    /// The browser generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_generation: Option<u64>,
    /// The tab that opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_tab_id: Option<String>,
}

/// A device offered by a permission prompt (`EmbeddedBrowserPermissionDeviceOption`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedBrowserPermissionDeviceOption {
    /// The device.
    pub device_id: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The vendor id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor_id: Option<u32>,
    /// The product id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_id: Option<u32>,
    /// The serial number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
}

crate::wire_string_enum! {
    /// Whether a shareable source is a screen or a window.
    pub enum ScreenShareSourceKind {
        /// A whole screen.
        Screen = "screen",
        /// A window.
        Window = "window",
    }
}

/// A screen offered by a screen share prompt (`EmbeddedBrowserPermissionScreenOption`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedBrowserPermissionScreenOption {
    /// The source.
    pub source_id: String,
    /// The name.
    pub name: String,
    /// The kind of source: a whole screen or a window, decided by main from the prefix of the
    /// desktopCapturer source id.
    pub kind: ScreenShareSourceKind,
    /// The thumbnail as a data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_data_url: Option<String>,
}

/// A permission prompt of the embedded browser from Main to the renderer; the kind decides
/// which dialog the renderer draws (`EmbeddedBrowserPermissionPromptEvent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum EmbeddedBrowserPermissionPromptEvent {
    /// A site permission.
    #[serde(rename = "permission")]
    Permission {
        /// The request.
        request_id: String,
        /// The site.
        origin: String,
        /// The permission.
        permission: String,
        /// The media types.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_types: Option<Vec<String>>,
        /// The guest web contents that asked; the renderer draws only in the owning tab, so
        /// a background request never shows on the current tab and gets approved by mistake.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guest_web_contents_id: Option<i64>,
    },
    /// A screen share.
    #[serde(rename = "screen-share")]
    ScreenShare {
        /// The request.
        request_id: String,
        /// The site.
        origin: String,
        /// The screens.
        screens: Vec<EmbeddedBrowserPermissionScreenOption>,
        /// Screen sharing has no tab anchor and leaves this out (fallback rendering).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guest_web_contents_id: Option<i64>,
    },
    /// A device selection.
    #[serde(rename = "device")]
    Device {
        /// The request.
        request_id: String,
        /// The site.
        origin: String,
        /// select-hid-device / select-usb-device / select-serial-port /
        /// select-bluetooth-device.
        permission: String,
        /// The devices.
        devices: Vec<EmbeddedBrowserPermissionDeviceOption>,
        /// The guest web contents that asked (available for serial/bluetooth; hid/usb lack
        /// it because of frame limits and the renderer falls back).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guest_web_contents_id: Option<i64>,
    },
}

/// The decision of the user on a permission prompt (`EmbeddedBrowserPermissionResolution`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all_fields = "camelCase")]
pub enum EmbeddedBrowserPermissionResolution {
    /// Always allow.
    #[serde(rename = "allow-always")]
    AllowAlways,
    /// Allow for the session.
    #[serde(rename = "allow-session")]
    AllowSession,
    /// Always block.
    #[serde(rename = "block-always")]
    BlockAlways,
    /// Dismiss.
    #[serde(rename = "dismiss")]
    Dismiss,
    /// Share a screen.
    #[serde(rename = "share-screen")]
    ShareScreen {
        /// The source.
        source_id: String,
    },
    /// Select a device.
    #[serde(rename = "select-device")]
    SelectDevice {
        /// The device.
        device_id: String,
    },
    /// Cancel.
    #[serde(rename = "cancel")]
    Cancel,
}

/// The answer to a permission prompt (`EmbeddedBrowserPermissionResolveRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedBrowserPermissionResolveRequest {
    /// The request.
    pub request_id: String,
    /// The decision.
    pub resolution: EmbeddedBrowserPermissionResolution,
}

crate::wire_string_enum! {
    /// A stored site permission decision.
    pub enum SitePermissionDecision {
        /// Allowed.
        Allow = "allow",
        /// Denied.
        Deny = "deny",
    }
}

/// The site permissions by origin and permission (`EmbeddedBrowserSitePermissionsSnapshot`).
pub type EmbeddedBrowserSitePermissionsSnapshot = crate::zcode_protocol::index::WireRecord<
    crate::zcode_protocol::index::WireRecord<SitePermissionDecision>,
>;

crate::wire_string_enum! {
    /// The new state of a site permission.
    pub enum SitePermissionUpdateState {
        /// Allow.
        Allow = "allow",
        /// Deny.
        Deny = "deny",
        /// Delete the record and ask every time.
        Ask = "ask",
    }
}

/// Changes one site permission (`EmbeddedBrowserSitePermissionUpdateRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddedBrowserSitePermissionUpdateRequest {
    /// The site.
    pub origin: String,
    /// The permission.
    pub permission: String,
    /// "ask" deletes the record and returns to asking every time.
    pub state: SitePermissionUpdateState,
}

/// Resets the permissions of one site (`EmbeddedBrowserSitePermissionResetRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddedBrowserSitePermissionResetRequest {
    /// The site.
    pub origin: String,
}

/// A bot reconnected a remote workspace (`BotRemoteWorkspaceReconnectedEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRemoteWorkspaceReconnectedEvent {
    /// The session.
    pub session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The remote target.
    pub target: RemoteTarget,
}

/// A request to connect a remote target (`ConnectRemoteRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRemoteRequest {
    /// The target.
    pub target: RemoteTarget,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// What triggered the connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_trigger: Option<RemoteWorkspaceConnectTrigger>,
    /// Whether installing the Source server is confirmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_source_server_install: Option<bool>,
}

/// Cancels a pending remote connection (`CancelPendingRemoteConnectionRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelPendingRemoteConnectionRequest {
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// Binds a workspace identity to a remote logical session
/// (`BindRemoteWorkspaceSessionContextRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindRemoteWorkspaceSessionContextRequest {
    /// The remote session.
    pub remote_session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
}

/// The bound workspace session context (`BindRemoteWorkspaceSessionContextResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindRemoteWorkspaceSessionContextResult {
    /// The Source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The remote session.
    pub remote_session_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// A desktop-only hint for replacing the tab generation in place; not a task routing
    /// identity, ignored by replayable phone clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_workspace_identity: Option<String>,
}

/// A successful bind over IPC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BindRemoteWorkspaceSessionContextIpcSuccess {
    /// Always true.
    pub success: crate::zcode_protocol::index::True,
    /// The bound context.
    pub result: BindRemoteWorkspaceSessionContextResult,
}

/// A failed bind over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindRemoteWorkspaceSessionContextIpcFailure {
    /// Always false.
    pub success: crate::zcode_protocol::index::False,
    /// The error text.
    pub error: String,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// Whether a retry may help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

/// The IPC result of a bind (`BindRemoteWorkspaceSessionContextIpcResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BindRemoteWorkspaceSessionContextIpcResult {
    /// Bound.
    Success(BindRemoteWorkspaceSessionContextIpcSuccess),
    /// Failed.
    Failure(BindRemoteWorkspaceSessionContextIpcFailure),
}

/// Declares the desktop command table: the enum, its key struct and the constant.
macro_rules! desktop_commands {
    ($($field:ident: $variant:ident = $name:literal,)+) => {
        crate::wire_string_enum! {
            /// A window-level desktop command (`DesktopCommandId`).
            pub enum DesktopCommandId {
                $(
                    #[doc = concat!("`", $name, "`.")]
                    $variant = $name,
                )+
            }
        }

        /// The desktop commands keyed like `DesktopCommandIds`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct DesktopCommandIds {
            $(
                #[doc = concat!("`", $name, "`.")]
                pub $field: DesktopCommandId,
            )+
        }

        /// The desktop commands (`DesktopCommandIds`).
        pub const DESKTOP_COMMAND_IDS: DesktopCommandIds = DesktopCommandIds {
            $($field: DesktopCommandId::$variant,)+
        };
    };
}

desktop_commands! {
    new_task: NewTask = "newTask",
    open_workspace: OpenWorkspace = "openWorkspace",
    close_active_context: CloseActiveContext = "closeActiveContext",
    close_window: CloseWindow = "closeWindow",
    minimize_window: MinimizeWindow = "minimizeWindow",
    toggle_maximize_window: ToggleMaximizeWindow = "toggleMaximizeWindow",
    toggle_full_screen: ToggleFullScreen = "toggleFullScreen",
    reset_window_size: ResetWindowSize = "resetWindowSize",
    reset_zoom: ResetZoom = "resetZoom",
    zoom_in: ZoomIn = "zoomIn",
    zoom_out: ZoomOut = "zoomOut",
    show_about: ShowAbout = "showAbout",
    open_changelog: OpenChangelog = "openChangelog",
    check_for_updates: CheckForUpdates = "checkForUpdates",
    relaunch_app: RelaunchApp = "relaunchApp",
    open_feedback: OpenFeedback = "openFeedback",
    open_community: OpenCommunity = "openCommunity",
    export_logs: ExportLogs = "exportLogs",
    toggle_dev_tools: ToggleDevTools = "toggleDevTools",
    open_resource_manager: OpenResourceManager = "openResourceManager",
    toggle_zcode_stdio_tap_dev_proxy: ToggleZCodeStdioTapDevProxy = "toggleZCodeStdioTapDevProxy",
    set_zcode_endpoint_production: SetZCodeEndpointProduction = "setZCodeEndpointProduction",
    set_zcode_endpoint_test: SetZCodeEndpointTest = "setZCodeEndpointTest",
    set_zcode_endpoint_custom: SetZCodeEndpointCustom = "setZCodeEndpointCustom",
    reset_zcode_endpoint: ResetZCodeEndpoint = "resetZCodeEndpoint",
    clear_all_data: ClearAllData = "clearAllData",
    clear_coding_plan_webview_storage: ClearCodingPlanWebviewStorage =
        "clearCodingPlanWebviewStorage",
    get_cua_os_support: GetCuaOsSupport = "getCuaOsSupport",
}

/// The operating system support of the CUA Helper (the macOS version threshold decision sent
/// by main to the renderer through GetCuaOsSupport) (`CuaOsSupport`).
/// - supported: the threshold is met (including non-version factors, e.g. a lenient result
///   when parsing fails).
/// - macos-below-minimum: macOS is below the promised floor (Helper LSMinimumSystemVersion
///   12.0); on older versions LaunchServices refuses to start the Helper with -10825 and
///   authorization appears to never respond.
/// - not-applicable: not darwin, no macOS version threshold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum CuaOsSupport {
    /// Supported.
    #[serde(rename = "supported")]
    Supported,
    /// macOS is too old.
    #[serde(rename = "macos-below-minimum")]
    MacosBelowMinimum {
        /// The minimum macOS version.
        minimum_mac_os: String,
        /// The current macOS version.
        current_mac_os: String,
    },
    /// Not macOS.
    #[serde(rename = "not-applicable")]
    NotApplicable,
}

/// The context of a remote connection (`RemoteConnectionContext`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectionContext {
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// What triggered the connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_trigger: Option<RemoteWorkspaceConnectTrigger>,
    /// Whether installing the Source server is confirmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_source_server_install: Option<bool>,
}

/// The result of a remote connection.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRemoteResult {
    /// Whether it connected.
    pub success: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// Whether a retry may help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The online connection target reused directly this time; credentials take no part in
    /// authentication and must not be persisted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reused_connection_target: Option<RemoteTarget>,
    /// The actual connection line confirmed by the Host while installing / upgrading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    /// WSL install / upgrade waits use the identity resolved this time; a failed preview must
    /// not choose the system default again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_wsl_target: Option<WSLConnectOptions>,
}

/// A success flag with an optional error text (`{ success: boolean; error?: string }`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlatformOperationResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The result of exporting the logs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExportLogsResult {
    /// Whether it succeeded.
    pub success: bool,
    /// The archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The payload of a ready browser view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewReadyPayload {
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The tab.
    pub tab_id: String,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
}

/// The payload of a browser view visibility change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewVisibilityPayload {
    /// Whether the pane is shown.
    pub visible: bool,
    /// The workspace key.
    pub workspace_key: String,
    /// The remote session.
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<String>,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
}

/// The guest reported by a `<webview>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewAttachGuestRequest {
    /// The key of the view.
    pub key: String,
    /// The web contents.
    pub web_contents_id: i64,
    /// true: commands of the agent without tabId read the visible page first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// The workspace key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_key: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The conversation a human browser tab belongs to; when missing main must keep it
    /// unclaimable so it never leaks across conversations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The residency generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residency_generation: Option<u64>,
}

/// The operations that need the host environment, in place of direct `window.zcode` access
/// (`IPlatformService`). Desktop and Web each provide an implementation and the UI consumes
/// this one interface. Only operations that must cross the process boundary and do not fit an
/// RPC service belong here (native dialogs, window life cycle control, ...); business services
/// (files, terminals, credentials, ...) use the RPC channel of IServiceAccessor.
pub trait IPlatformService: Send + Sync {
    /// Whether opening local files of this client with default applications and directory
    /// operations are supported; Web lacks it.
    fn can_open_local_files(&self) -> Option<bool> {
        None
    }

    /// Whether the file dialog of this platform returns local absolute paths the agent can
    /// access.
    fn can_select_file_path(&self) -> Option<bool> {
        None
    }

    /// The plugin UI sandbox platform port. Only the desktop implements it; web / phone
    /// remote control return `None` and plugin-ui falls back to ordinary MCP tool cards.
    fn plugin_sandbox(&self) -> Option<&dyn PluginSandboxPlatformPort> {
        None
    }

    /// Opens the system directory dialog; the chosen path or `None`.
    fn select_directory(&self) -> Result<Option<String>, SharedError>;

    /// Opens the multi-directory dialog; local paths the Host can access, empty on cancel. Not
    /// provided on Web.
    fn select_directories(&self) -> Option<Result<Vec<String>, SharedError>> {
        None
    }

    /// Opens the system file dialog; the chosen file or `None`.
    fn select_file(&self) -> Result<Option<String>, SharedError>;

    /// Opens the multi-file dialog; the chosen files, empty on cancel.
    fn select_files(&self) -> Option<Result<Vec<String>, SharedError>> {
        None
    }

    /// Writes a file through the native save dialog of the host; plain Web does not provide it.
    fn save_file(&self, _payload: &SaveFileRequest) -> Option<Result<SaveFileResult, SharedError>> {
        None
    }

    /// The local applications registered for the file type; desktop only, Web/phone empty.
    fn get_file_applications(
        &self,
        _target: &FileApplicationTarget,
    ) -> Option<Result<Vec<FileApplicationInfo>, SharedError>> {
        None
    }

    /// Opens a file with a given local application; the application id is resolved by the
    /// host, never an arbitrary command.
    fn open_file_with_application(
        &self,
        _application_id: &str,
        _target: &FileApplicationTarget,
    ) -> Option<Result<PlatformOperationResult, SharedError>> {
        None
    }

    /// Prints the print media layout of the current web contents to PDF (vector text) with the
    /// Chromium print engine. The page size comes from the @page CSS injected by the renderer
    /// (preferCSSPageSize); desktop only.
    fn print_page_to_pdf(&self) -> Option<Result<PrintPageToPdfResult, SharedError>> {
        None
    }

    /// Turns a local desktop video path authorized by the Agent into a host URL a media element
    /// can read.
    fn create_local_media_preview_url(&self, _path: &str) -> Option<String> {
        None
    }

    /// Creates a text attachment file in the temporary directory of the host ~/.zcode. Phone
    /// remote control must write it to the desktop host through the shared-host/platform proxy,
    /// so large texts never enter the prompt payload.
    fn create_temp_text_attachment(
        &self,
        _payload: &CreateTempTextAttachmentRequest,
    ) -> Option<Result<CreateTempTextAttachmentResult, SharedError>> {
        None
    }

    /// Writes the bytes of one version of a dwf artifact as a copy on the host machine (only
    /// when the path is empty) and returns its path. Desktop only: phone remote control and
    /// plain Web cannot "open a file with a local App", so absent means no entry.
    fn materialize_workflow_artifact_file(
        &self,
        _payload: &MaterializeWorkflowArtifactFileRequest,
    ) -> Option<Result<MaterializeWorkflowArtifactFileResult, SharedError>> {
        None
    }

    /// Subscribes to the remote connection logs of this window.
    fn on_remote_connection_log(&self, handler: Handler<RemoteConnectionRuntimeLog>) -> Disposer;

    /// Subscribes to remote workspace session closes.
    fn on_remote_session_closed(&self, handler: Handler<RemoteSessionClosedEvent>) -> Disposer;

    /// Subscribes to the logical session changes after an automatic Source reconnect.
    fn on_remote_session_reconnected(
        &self,
        _handler: Handler<RemoteSessionReconnectedEvent>,
    ) -> Option<Disposer> {
        None
    }

    /// Checks whether the directory is open in another window; if so activates that window and
    /// switches to its tab.
    fn activate_or_set_workspace(&self, path: &str) -> Result<bool, SharedError>;

    /// Connects a remote target (desktop: a remote session in this window; Web: an HTTP API).
    fn connect_remote(
        &self,
        options: &RemoteTarget,
        request_id: Option<&str>,
        context: Option<&RemoteConnectionContext>,
    ) -> Result<ConnectRemoteResult, SharedError>;

    /// Desktop only: asks for the workspace-less settings attachment of an online Source.
    fn request_source_settings_attachment(
        &self,
        _source_server_id: &str,
    ) -> Option<Result<String, SharedError>> {
        None
    }

    /// Cancels a remote connection of this window that has not completed (optional: Web may
    /// ignore it).
    fn cancel_pending_remote_connection(
        &self,
        _request_id: Option<&str>,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Binds the canonical workspace identity to a created remote logical session.
    fn bind_remote_workspace_session_context(
        &self,
        _context: &BindRemoteWorkspaceSessionContextRequest,
    ) -> Option<Result<BindRemoteWorkspaceSessionContextResult, SharedError>> {
        None
    }

    /// Starts Web remote control for the current workspace.
    fn start_web_remote_control(
        &self,
        context: &WebRemoteControlContext,
    ) -> Result<WebRemoteControlStartOperationResult, SharedError>;

    /// Stops the Web remote control of this window.
    fn stop_web_remote_control(&self) -> Result<(), SharedError>;

    /// The Web remote control state of this window.
    fn get_web_remote_control_status(&self) -> Result<WebRemoteControlStatus, SharedError>;

    /// The desktop OAuth session notification; main rereads the credentials itself and decides
    /// whether to resume remote control. Returns false when not provided.
    fn notify_web_remote_control_auth_state_changed(
        &self,
        _change: &WebRemoteControlAuthStateChange,
    ) -> bool {
        false
    }

    /// Subscribes to Web remote control state changes; older platforms may not provide it and
    /// the UI keeps polling as a fallback.
    fn on_web_remote_control_status_changed(
        &self,
        _handler: Handler<WebRemoteControlStatus>,
    ) -> Option<Disposer> {
        None
    }

    /// Releases a remote session created in this window.
    fn dispose_remote_session(&self, session_id: &str) -> Result<(), SharedError>;

    /// Whether the local Docker daemon is available.
    fn is_docker_available(&self) -> Result<bool, SharedError>;

    /// The local WSL distributions.
    fn list_wsl_distros(&self) -> Result<Vec<WSLDistro>, SharedError>;

    /// The Docker containers that can be connected.
    fn list_docker_containers(&self) -> Result<Vec<DockerContainerInfo>, SharedError>;

    /// The aliases of the SSH config of this machine for quick form filling.
    fn list_ssh_config_aliases(&self) -> Result<Vec<SSHConfigAliasOption>, SharedError>;

    /// Reads the native MCP user directory configuration of the host environment; phone remote
    /// control forwards through the connected desktop host.
    fn load_mcp_from_user_directory(
        &self,
        _payload: Option<&LoadCliMcpFromUserDirectoryRequest>,
    ) -> Option<Result<LoadCliMcpFromUserDirectoryResult, SharedError>> {
        None
    }

    /// Writes the native MCP user directory configuration of the host environment; plain Web
    /// without host returns unsupported.
    fn save_mcp_to_user_directory(
        &self,
        _payload: &SaveCliMcpToUserDirectoryRequest,
    ) -> Option<Result<PlatformOperationResult, SharedError>> {
        None
    }

    /// Migrates the legacy Common MCP configuration; only the host environment can do it, and
    /// phone remote control forwards through the desktop attachment.
    fn migrate_legacy_common_mcp(
        &self,
        _payload: Option<&MigrateLegacyCommonMcpRequest>,
    ) -> Option<Result<MigrateLegacyCommonMcpResult, SharedError>> {
        None
    }

    /// Opens an external URL (OAuth jumps to the browser).
    fn open_external(&self, url: &str);

    /// Reads the real App icon by its system application id; platforms other than desktop may
    /// not provide it.
    fn get_application_icon(
        &self,
        _request: &ApplicationIconRequest,
    ) -> Option<Result<Option<ApplicationIconInfo>, SharedError>> {
        None
    }

    /// Opens the feedback entry; the platform resolves the final address.
    fn open_feedback(&self) -> Result<(), SharedError>;

    /// Subscribes to main opening the built-in feedback dialog (desktop).
    fn on_open_feedback_dialog(&self, _handler: Signal) -> Option<Disposer> {
        None
    }

    /// Subscribes to main opening the "my tickets" panel (desktop).
    fn on_open_tickets_panel(&self, _handler: Signal) -> Option<Disposer> {
        None
    }

    /// Opens the user community entry; the platform resolves the channel of the language.
    fn open_community(&self) -> Result<(), SharedError>;

    /// Whether a user community entry exists for the language.
    fn can_open_community(&self, locale: Locale) -> Result<bool, SharedError>;

    /// Opens the path in the system file manager.
    fn open_in_file_manager(&self, path: &str) -> Result<PlatformOperationResult, SharedError>;

    /// Opens a local file with the default system application; plain Web returns unsupported.
    fn open_external_file(
        &self,
        _path: &str,
    ) -> Option<Result<PlatformOperationResult, SharedError>> {
        None
    }

    /// Opens the full permission onboarding of ZCode Computer Use. Desktop only.
    fn open_cua_permission_onboarding(
        &self,
        _options: Option<&OpenCuaPermissionOnboardingOptions>,
    ) -> Option<Result<CuaAccessibilitySettingsResult, SharedError>> {
        None
    }

    /// Cancels the onboarding participant this renderer started with `operation_id`. Desktop
    /// only; returns false when not provided.
    fn cancel_cua_permission_onboarding(&self, _operation_id: &str) -> bool {
        false
    }

    /// Warms up and caches the verified Helper path and fingerprint so the following dragstart
    /// can call startDrag synchronously. Must be called when the drag panel mounts: the native
    /// Electron drag requires startDrag synchronously in the dragstart event chain and cannot
    /// wait for asynchronous install/verify I/O (or the OS drag gesture window is missed).
    /// Desktop only.
    fn prepare_cua_helper_permission_drag(
        &self,
    ) -> Option<Result<PrepareCuaHelperPermissionDragResult, SharedError>> {
        None
    }

    /// Drags Helper.app from the permission panel into the macOS permission list. Desktop only;
    /// returns false when not provided.
    fn start_cua_helper_permission_drag(&self) -> bool {
        false
    }

    /// Reports the OAuth state to the main process for deep link routing.
    fn register_oauth_state(&self, payload: &OAuthStateRegistration);

    /// Registers the OAuth deep link callback; the disposer removes only this callback.
    fn on_oauth_callback(&self, callback: Handler<String>) -> Disposer;

    /// Registers the payment deep link callback; the disposer removes only this callback.
    fn on_payment_callback(&self, callback: Handler<String>) -> Disposer;

    /// Registers the `zcode://share/import?code=...` import intent (the share code).
    fn on_share_import(&self, _callback: Handler<String>) -> Option<Disposer> {
        None
    }

    /// Tells the main process the renderer is ready, which forwards the cached cold start deep
    /// links.
    fn notify_renderer_ready(&self);

    /// Triggers the system notification of a task state; the host decides whether to show it.
    fn show_task_notification(&self, payload: &TaskNotificationPayload);

    /// Opens the "import again from the old data directory" window (the settings entry).
    fn open_data_root_import(&self);

    /// Desktop: regenerates the pairing QR code of Web remote control and resets the session.
    fn refresh_web_remote_control_pairing(
        &self,
        context: &WebRemoteControlContext,
    ) -> Result<WebRemoteControlStartOperationResult, SharedError>;

    /// Main to renderer: a bot reconnected a remote workspace.
    fn on_bot_remote_workspace_reconnected(
        &self,
        callback: Handler<BotRemoteWorkspaceReconnectedEvent>,
    ) -> Disposer;

    /// Syncs the workspace paths of every tab of this window to the main process (cross window
    /// deduplication).
    fn sync_window_tabs(&self, paths: &[String]);

    /// Syncs the workspaces Web remote control may switch to; the Web fallback may ignore it.
    fn sync_web_remote_control_workspaces(&self, _workspaces: &[WebRemoteControlWorkspaceTarget]) {}

    /// Registers the handler of workspace reconnect requests from the phone.
    fn on_web_remote_control_reconnect_workspace(
        &self,
        _handler: Box<
            dyn Fn(
                    &WebRemoteControlReconnectWorkspaceRequest,
                ) -> WebRemoteControlReconnectWorkspaceResult
                + Send
                + Sync,
        >,
    ) -> Option<Disposer> {
        None
    }

    /// Syncs the unread task count of this window to the host for the Dock / taskbar badge.
    fn sync_window_unread_count(&self, count: u64);

    /// The active task of this window changed; Main publishes the global PiP focus only while
    /// this window is in front.
    fn sync_active_task_session(&self, session_id: Option<&str>);

    /// Syncs application settings main must know at once (a `Partial<AppSettings>` patch as
    /// JSON, keys of `crate::protocol::AppSettings`); the Web fallback may ignore it.
    fn sync_app_settings(&self, _patch: &serde_json::Map<String, Value>) {}

    /// The "close to tray" capability, probed by desktop main; Web / phone remote control have
    /// no bridge and do not provide it. The settings page uses it to disable the Linux switch.
    fn get_close_to_tray_capability(
        &self,
    ) -> Option<Result<DesktopCloseToTrayCapability, SharedError>> {
        None
    }

    /// The recording switch of the shortcut settings page; desktop main removes configurable
    /// menu accelerators meanwhile. Web may ignore it.
    fn set_shortcut_recording_active(&self, _active: bool) {}

    /// Registers main asking to focus a workspace tab.
    fn on_focus_tab(&self, handler: Handler<String>) -> Disposer;

    /// Registers main creating a new tab.
    fn on_new_tab(&self, handler: Signal) -> Disposer;

    /// Registers main asking to close the current context.
    fn on_close_active_context_request(&self, _handler: Signal) -> Option<Disposer> {
        None
    }

    /// Registers the embedded browser webview asking to open a new page.
    fn on_open_browser_url(
        &self,
        _handler: Handler<EmbeddedBrowserOpenUrlRequest>,
    ) -> Option<Disposer> {
        None
    }

    /// Registers permission prompts of the embedded browser (main to renderer).
    fn on_embedded_browser_permission_prompt(
        &self,
        _handler: Handler<EmbeddedBrowserPermissionPromptEvent>,
    ) -> Option<Disposer> {
        None
    }

    /// Returns the decision of the user on a permission prompt (renderer to main); false when
    /// not provided.
    fn resolve_embedded_browser_permission_prompt(
        &self,
        _request: &EmbeddedBrowserPermissionResolveRequest,
    ) -> bool {
        false
    }

    /// Reads the site permission records of the embedded browser (settings "site
    /// permissions").
    fn get_embedded_browser_site_permissions(
        &self,
    ) -> Option<Result<EmbeddedBrowserSitePermissionsSnapshot, SharedError>> {
        None
    }

    /// Changes / deletes one site permission; returns the updated snapshot.
    fn set_embedded_browser_site_permission(
        &self,
        _request: &EmbeddedBrowserSitePermissionUpdateRequest,
    ) -> Option<Result<EmbeddedBrowserSitePermissionsSnapshot, SharedError>> {
        None
    }

    /// Clears every site permission record.
    fn clear_embedded_browser_site_permissions(
        &self,
    ) -> Option<Result<EmbeddedBrowserSitePermissionsSnapshot, SharedError>> {
        None
    }

    /// Resets every permission record of one site (deletes all persisted decisions of the
    /// origin); returns the updated snapshot.
    fn reset_embedded_browser_site_permission(
        &self,
        _request: &EmbeddedBrowserSitePermissionResetRequest,
    ) -> Option<Result<EmbeddedBrowserSitePermissionsSnapshot, SharedError>> {
        None
    }

    /// Registers the first browser command of the agent building its controlled view
    /// (opening a browser-use tab automatically).
    fn on_browser_view_ready(
        &self,
        _handler: Handler<BrowserViewReadyPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Refreshes the operation state of a tab when browser-use hits a real tab.
    fn on_browser_view_operation(
        &self,
        _handler: Handler<BrowserViewOperationPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// The browser visibility capability: explicitly shows / hides the current IAB
    /// browser-use pane.
    fn on_browser_view_visibility(
        &self,
        _handler: Handler<BrowserViewVisibilityPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// The single-tab sync of the Agent setViewportSize and the free size of the renderer.
    fn on_browser_view_viewport_changed(
        &self,
        _handler: Handler<BrowserViewViewportChangedPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Registers main preparing a background guest surface before a screenshot.
    fn on_browser_view_screenshot_surface_prepare(
        &self,
        _handler: Handler<BrowserViewScreenshotSurfacePreparePayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Registers main releasing the background guest surface after a screenshot.
    fn on_browser_view_screenshot_surface_release(
        &self,
        _handler: Handler<BrowserViewScreenshotSurfaceReleasePayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Reports the screenshot surface of the target guest stable over consecutive animation
    /// frames; false when not provided.
    fn browser_view_screenshot_surface_ready(
        &self,
        _payload: &BrowserViewScreenshotSurfaceReadyPayload,
    ) -> bool {
        false
    }

    /// Registers main closing a browser tab.
    fn on_browser_view_close_tab(
        &self,
        _handler: Handler<BrowserViewCloseTabNotification>,
    ) -> Option<Disposer> {
        None
    }

    /// Main asks the renderer to unload a guest and keep the logical shell.
    fn on_browser_view_suspend(
        &self,
        _handler: Handler<BrowserViewResidencyTransitionPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Main asks the renderer to mount a guest again for a suspended shell.
    fn on_browser_view_restore(
        &self,
        _handler: Handler<BrowserViewResidencyTransitionPayload>,
    ) -> Option<Disposer> {
        None
    }

    /// Registers main creating a new task.
    fn on_new_task(&self, handler: Signal) -> Disposer;

    /// Registers main opening a workspace.
    fn on_open_workspace(&self, handler: Signal) -> Disposer;

    /// Registers main opening a local workspace directory directly through a deep link.
    fn on_open_workspace_path(&self, _handler: Handler<String>) -> Option<Disposer> {
        None
    }

    /// Registers window full screen changes.
    fn on_window_fullscreen_changed(&self, handler: Handler<bool>) -> Disposer;

    /// Reads the maximized state of the desktop window and the native rounded corner support.
    fn get_desktop_window_chrome_state(
        &self,
    ) -> Option<Result<DesktopWindowChromeState, SharedError>> {
        None
    }

    /// Registers changes of the desktop window chrome state.
    fn on_desktop_window_chrome_state_changed(
        &self,
        _handler: Handler<DesktopWindowChromeState>,
    ) -> Option<Disposer> {
        None
    }

    /// Reads the current safe insets of the native window controls synchronously, for the first
    /// screen; the inner `None` is the TypeScript `null`.
    fn get_window_controls_overlay_metrics(&self) -> Option<Option<WindowControlsOverlayMetrics>> {
        None
    }

    /// Registers changes of the safe insets of the native window controls.
    fn on_window_controls_overlay_changed(
        &self,
        _handler: Handler<WindowControlsOverlayMetrics>,
    ) -> Option<Disposer> {
        None
    }

    /// Reads the page zoom level of the desktop window; the Web fallback may return 0.
    fn get_desktop_zoom_level(&self) -> Option<Result<DesktopZoomState, SharedError>> {
        None
    }

    /// Registers changes of the page zoom level of the desktop window.
    fn on_desktop_zoom_level_changed(
        &self,
        _handler: Handler<DesktopZoomState>,
    ) -> Option<Disposer> {
        None
    }

    /// Registers the jump to a task after the user clicks its system notification.
    fn on_task_notification_click(&self, handler: Handler<String>) -> Disposer;

    /// Exports the logs: packs ~/.zcode/v2 and the external agent logs into a zip and reveals
    /// it in the system file browser.
    fn export_logs(&self) -> Result<ExportLogsResult, SharedError>;

    /// Captures the current window for error feedback; the Web fallback may return `None`.
    fn capture_window_screenshot(
        &self,
    ) -> Option<Result<Option<WindowScreenshotResult>, SharedError>> {
        None
    }

    /// The trusted host navigates a guest it carries; main authorizes directories of local
    /// HTML.
    fn browser_view_load_url(
        &self,
        _web_contents_id: i64,
        _url: &str,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Reported by a `<webview>` guest.
    fn browser_view_attach_guest(
        &self,
        _payload: &BrowserViewAttachGuestRequest,
    ) -> Option<Result<BrowserGuestAttachResult, SharedError>> {
        None
    }

    /// Before rebuilding a `<webview>`, main disconnects the CDP of the old guest exactly;
    /// false means the old node must not be destroyed.
    fn browser_view_detach_guest(
        &self,
        _key: &str,
        _web_contents_id: i64,
    ) -> Option<Result<bool, SharedError>> {
        None
    }

    /// The user explicitly closes a Browser tab; a different IPC authority from budget
    /// suspends.
    fn browser_view_close_tab(
        &self,
        _payload: &BrowserViewCloseTabRequest,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Reports selected/visible/loading and the restore metadata.
    fn browser_view_report_residency(
        &self,
        _payload: &BrowserViewResidencyReportPayload,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// The renderer unloaded the guest of the given generation.
    fn browser_view_suspend_ready(
        &self,
        _tab_id: &str,
        _generation: u64,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// The user selects a suspended tab; main restores it single-flight.
    fn browser_view_ensure_resident(
        &self,
        _payload: &BrowserViewCloseTabRequest,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Reads the persisted logical shells when a workspace/task starts.
    fn browser_view_restore_tabs(
        &self,
        _payload: &BrowserViewRestoreTabsRequest,
    ) -> Option<Result<Vec<BrowserViewRestoredTabShell>, SharedError>> {
        None
    }

    /// Writes the free size of the renderer back to main; `None` restores the natural viewport
    /// of the host.
    fn browser_view_update_viewport(
        &self,
        _tab_id: &str,
        _viewport: Option<&BrowserViewportSize>,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Imports cookies and LocalStorage once from the automatically found local Chrome
    /// profile.
    fn import_chrome_browser_data(
        &self,
        _options: Option<&ChromeBrowserDataImportOptions>,
    ) -> Option<Result<ChromeBrowserDataImportResult, SharedError>> {
        None
    }

    /// Clears the persisted partition of the embedded browser; `cache` keeps authentication
    /// data (`all_sites == false`), `all` clears every site.
    fn clear_embedded_browser_data(
        &self,
        _all_sites: bool,
    ) -> Option<Result<EmbeddedBrowserDataClearResult, SharedError>> {
        None
    }

    /// Registers a downloaded new version (the version number).
    fn on_update_ready(&self, callback: Handler<String>) -> Disposer;

    /// Registers the result of a manual update check (toast feedback).
    fn on_update_check_result(&self, callback: Handler<UpdateCheckResultPayload>) -> Disposer;

    /// Registers continuous state changes of the automatic update.
    fn on_update_state_changed(&self, _callback: Handler<UpdateStatePayload>) -> Option<Disposer> {
        None
    }

    /// Reads the current automatic update state, making up for asynchronous events lost when
    /// the menu opens.
    fn get_update_state(&self) -> Option<Result<UpdateStatePayload, SharedError>> {
        None
    }

    /// The user confirms downloading the found version in the update dialog.
    fn download_update(&self) -> Result<(), SharedError>;

    /// The user cancels the running download in the update dialog.
    fn cancel_update_download(&self) -> Result<(), SharedError>;

    /// Opens the separate update window of the desktop; others may not provide it and fall
    /// back to the embedded dialog.
    fn open_update_status_window(&self) -> Option<Result<(), SharedError>> {
        None
    }

    /// Reads whether updates download and install automatically; non-desktop returns the
    /// default.
    fn get_auto_update_preferences(&self) -> Option<Result<bool, SharedError>> {
        None
    }

    /// Writes the "download and install updates automatically from now on" preference;
    /// non-desktop may no-op.
    fn set_auto_download_and_install_updates(
        &self,
        _enabled: bool,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// The user skips the found version; the main process persists it per channel.
    fn skip_update_version(&self, version: &str) -> Result<(), SharedError>;

    /// The number of sessions running on the desktop; non-desktop may return 0.
    fn get_desktop_session_activity(&self) -> Option<Result<u64, SharedError>> {
        None
    }

    /// The state of the development stdio tap proxy; non-desktop platforms may not provide it.
    fn get_zcode_stdio_tap_dev_state(&self) -> Option<Result<ZCodeStdioTapDevState, SharedError>> {
        None
    }

    /// Whether this is a local development run (desktop injects !app.isPackaged; Web may leave
    /// it out).
    fn is_local_development_runtime(&self) -> Option<bool> {
        None
    }

    /// The settings file was updated by a desktop menu command; the renderer refreshes its
    /// settings snapshot.
    fn on_settings_changed(&self, _callback: Signal) -> Option<Disposer> {
        None
    }

    /// The application language resolved by desktop main changed; used by light windows
    /// without settingService.
    fn on_application_locale_changed(&self, _callback: Handler<Locale>) -> Option<Disposer> {
        None
    }

    /// The system language of the host; desktop main reads it, Web may fall back to
    /// navigator.language.
    fn get_system_locale(&self) -> Option<Result<Locale, SharedError>> {
        None
    }

    /// Registers the release notes after an update.
    fn on_post_update_release_notes(
        &self,
        callback: Handler<PostUpdateReleaseNotesPayload>,
    ) -> Disposer;

    /// Marks the release notes of this version as read so the main process can clear the
    /// persisted state.
    fn acknowledge_post_update_release_notes(&self, version: &str) -> Result<(), SharedError>;

    /// The user confirms restarting to install the update.
    fn quit_and_install_update(&self) -> Result<(), SharedError>;

    /// The installed editors / terminals; with a file path, the local applications matching
    /// its type are added (with icons).
    fn get_installed_editors(
        &self,
        file_path: Option<&str>,
    ) -> Result<Vec<EditorInfo>, SharedError>;

    /// Opens a path with the given editor.
    fn open_in_editor(
        &self,
        editor_id: &str,
        path: &str,
        options: Option<&OpenInEditorOptions>,
    ) -> Result<PlatformOperationResult, SharedError>;

    /// Runs a window-level desktop command (title bar menu, zoom, window control, ...). The
    /// return value passes the return of the main process handler through (most commands
    /// return nothing; GetCuaOsSupport returns CuaOsSupport), so it is JSON.
    fn execute_desktop_command(&self, command: DesktopCommandId) -> Result<Value, SharedError>;

    /// Syncs the application menu language, which makes the main process rebuild the native
    /// menu.
    fn set_application_locale(&self, locale: Locale) -> Result<(), SharedError>;

    /// Syncs the light/dark title bar of the desktop, which colours the native window control
    /// buttons.
    fn set_title_bar_theme(&self, theme: DesktopTitleBarTheme) -> Result<(), SharedError>;

    /// The stable identifier of this device.
    ///
    /// - Desktop: SHA-256 of the userData path, always stable and unique.
    /// - Phone (Web remote control): a fingerprint of physical properties (browserPlatform |
    ///   screen.width | screen.height | colorDepth), robust against browser / network /
    ///   language / time zone changes; only changing the phone changes it.
    fn get_device_id(&self) -> String;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_source_urls_restore_the_file_address() {
        let encoded = "file%3A%2F%2F%2FUsers%2Fme%2Fsite%2F";
        let url = format!("zcode-html://preview/{encoded}/docs/index.html?x=1#top");
        assert_eq!(
            browser_preview_source_url(&url),
            "file:///Users/me/site/docs/index.html?x=1#top"
        );
        let escape = format!("zcode-html://preview/{encoded}/../secret.txt");
        assert_eq!(browser_preview_source_url(&escape), escape);
        assert_eq!(
            browser_preview_source_url("https://example.com/a"),
            "https://example.com/a"
        );
    }

    #[test]
    fn media_preview_urls_encode_the_path() {
        assert_eq!(
            build_local_media_preview_url("/tmp/a b/c.mp4"),
            "zcode-media://local/preview?path=%2Ftmp%2Fa+b%2Fc.mp4"
        );
    }

    #[test]
    fn desktop_commands_match_the_table() {
        assert_eq!(DesktopCommandId::ALL.len(), 28);
        assert_eq!(
            DESKTOP_COMMAND_IDS.get_cua_os_support.as_str(),
            "getCuaOsSupport"
        );
        let support: CuaOsSupport = serde_json::from_value(serde_json::json!({
            "kind": "macos-below-minimum", "minimumMacOs": "12.0", "currentMacOs": "11.7"
        }))
        .expect("a support state");
        assert!(matches!(support, CuaOsSupport::MacosBelowMinimum { .. }));
    }
}
