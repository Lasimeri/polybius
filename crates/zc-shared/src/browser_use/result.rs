//! Port of `packages/shared/src/browser-use/result.ts`: the unified result of browser commands
//! and its parts (tab summaries, user tabs, dialogs, response metadata, recordings).
//!
//! The snapshot schemas and types come from `browser_use::snapshot` (another lane; coded against
//! the names docs/PORTING.md section 3 predicts). Literal fields of standalone objects are
//! one-variant enums; `dialog` (nullable and optional) is `zc_json::Maybe`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string, unknown};

use super::backend::{BrowserBackendType, browser_backend_type_schema};
use super::command_metadata::{BrowserViewportSize, browser_viewport_size_schema};
use super::commands::{
    BrowserErrorCode, BrowserPageState, browser_error_code_schema, browser_page_state_schema,
};
use super::snapshot::{
    BrowserSnapshot, BrowserSnapshotElement, browser_snapshot_element_schema,
    browser_snapshot_schema,
};

/// The summary of a controlled tab (returned by the list command): the agent addresses a
/// specific tab (including tabs a human opened) by tabId.
pub fn browser_tab_summary_schema() -> Schema {
    object([
        ("tabId", string()),
        ("url", string()),
        ("title", string()),
        // The guest's real current CSS viewport; both normal and free-size must return it.
        ("viewport", browser_viewport_size_schema()),
        // The built-in browser tab main saw visible or active last. After the user changes the
        // address by hand, the agent binds and reads the current page first instead of misreading
        // the session's default tab.
        ("active", boolean().optional()),
        (
            "lifecycle",
            enum_(&["active", "deliverable", "handoff"]).optional(),
        ),
    ])
    .strict()
}

/// The lifecycle of a controlled tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserTabLifecycle {
    /// `"active"`
    Active,
    /// `"deliverable"`
    Deliverable,
    /// `"handoff"`
    Handoff,
}

/// The type inferred from [`browser_tab_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabSummary {
    /// The tab.
    pub tab_id: String,
    /// The URL.
    pub url: String,
    /// The title.
    pub title: String,
    /// The real CSS viewport.
    pub viewport: BrowserViewportSize,
    /// Whether main saw it visible or active last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// The lifecycle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<BrowserTabLifecycle>,
}

/// A user IAB tab the current browser session has not claimed yet; ordinary tab commands are not
/// allowed before the claim.
pub fn browser_user_tab_info_schema() -> Schema {
    object([
        ("id", string().min(1)),
        ("lastOpened", string().optional()),
        ("tabGroup", string().optional()),
        ("title", string().optional()),
        ("url", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`browser_user_tab_info_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserUserTabInfo {
    /// The tab.
    pub id: String,
    /// When it was last opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened: Option<String>,
    /// The tab group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_group: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A JS dialog (returned by getDialog).
pub fn browser_dialog_schema() -> Schema {
    object([
        (
            "type",
            enum_(&["alert", "confirm", "prompt", "beforeunload"]),
        ),
        ("message", string()),
        ("defaultPrompt", string().optional()),
    ])
    .strict()
}

/// The kind of a JS dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserDialogType {
    /// `"alert"`
    Alert,
    /// `"confirm"`
    Confirm,
    /// `"prompt"`
    Prompt,
    /// `"beforeunload"`
    Beforeunload,
}

/// The type inferred from [`browser_dialog_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDialog {
    /// The kind.
    #[serde(rename = "type")]
    pub type_: BrowserDialogType,
    /// The message.
    pub message: String,
    /// The default prompt text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_prompt: Option<String>,
}

/// The UI and client metadata of a browser command; it never becomes a model image block by
/// itself.
pub fn browser_response_meta_schema() -> Schema {
    object([
        ("browserUse", literal(true)),
        ("backendType", browser_backend_type_schema()),
        ("browserId", string().min(1)),
        ("browserGeneration", number().int().nonnegative()),
        ("openTabIds", array(string())),
        ("tabId", string().optional()),
        ("currentUrl", string().optional()),
        (
            "lifecycle",
            enum_(&["active", "deliverable", "handoff", "closed"]).optional(),
        ),
    ])
    .strict()
}

/// The lifecycle reported in response metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserResponseLifecycle {
    /// `"active"`
    Active,
    /// `"deliverable"`
    Deliverable,
    /// `"handoff"`
    Handoff,
    /// `"closed"`
    Closed,
}

/// The type inferred from [`browser_response_meta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserResponseMeta {
    /// Always `true`.
    pub browser_use: bool,
    /// The backend family.
    pub backend_type: BrowserBackendType,
    /// The runtime browser.
    pub browser_id: String,
    /// The runtime browser generation.
    pub browser_generation: u64,
    /// The open tabs.
    pub open_tab_ids: Vec<String>,
    /// The tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<String>,
    /// The current URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_url: Option<String>,
    /// The lifecycle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<BrowserResponseLifecycle>,
}

/// The video of a finished recording.
pub fn browser_recording_artifact_schema() -> Schema {
    object([
        ("path", string().min(1)),
        ("mimeType", literal("video/webm")),
        ("width", number().int().positive()),
        ("height", number().int().positive()),
        ("fps", number().positive()),
        ("durationMs", number().nonnegative()),
        ("frameCount", number().int().nonnegative()),
    ])
    .strict()
}

/// The literal `mimeType: "video/webm"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserRecordingMimeType {
    /// `"video/webm"`
    #[default]
    #[serde(rename = "video/webm")]
    VideoWebm,
}

/// The type inferred from [`browser_recording_artifact_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingArtifact {
    /// The video file.
    pub path: String,
    /// Always `"video/webm"`.
    pub mime_type: BrowserRecordingMimeType,
    /// The width.
    pub width: u64,
    /// The height.
    pub height: u64,
    /// Frames per second.
    pub fps: f64,
    /// The duration.
    pub duration_ms: f64,
    /// The number of frames.
    pub frame_count: u64,
}

/// An asynchronous WebView recording job.
pub fn browser_recording_job_schema() -> Schema {
    object([
        ("id", string().min(1)),
        (
            "status",
            enum_(&["running", "completed", "failed", "cancelled"]),
        ),
        (
            "phase",
            enum_(&[
                "preparing",
                "capturing",
                "finalizing",
                "completed",
                "failed",
                "cancelled",
            ]),
        ),
        ("progress", number().min(0).max(1)),
        ("startedAt", number().nonnegative()),
        ("updatedAt", number().nonnegative()),
        ("artifact", browser_recording_artifact_schema().optional()),
        ("error", string().optional()),
    ])
    .strict()
}

/// The status of a recording job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserRecordingStatus {
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
}

/// The phase of a recording job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserRecordingPhase {
    /// `"preparing"`
    Preparing,
    /// `"capturing"`
    Capturing,
    /// `"finalizing"`
    Finalizing,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
}

/// The type inferred from [`browser_recording_job_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingJob {
    /// The job.
    pub id: String,
    /// The status.
    pub status: BrowserRecordingStatus,
    /// The phase.
    pub phase: BrowserRecordingPhase,
    /// The progress in [0, 1].
    pub progress: f64,
    /// When it started.
    pub started_at: f64,
    /// When it was updated.
    pub updated_at: f64,
    /// The video, once finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<BrowserRecordingArtifact>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The unified result of browser commands (one source for the agent BrowserControlPort, the
/// protocol result and the main executor). Screenshots come as image; navigation and getState as
/// state; snapshot as snapshot; list as tabs; failures as a structured error.
pub fn browser_command_result_schema() -> Schema {
    object([
        ("ok", boolean()),
        ("state", browser_page_state_schema().optional()),
        ("snapshot", browser_snapshot_schema().optional()),
        (
            "image",
            object([("base64", string()), ("mimeType", literal("image/png"))])
                .strict()
                .optional(),
        ),
        // Returned by list: only the tabs visible in the current window, workspace, session and
        // generation scope.
        ("tabs", array(browser_tab_summary_schema()).optional()),
        // Returned by BrowserUser.openTabs(); strictly apart from the session's own tabs.list().
        ("userTabs", array(browser_user_tab_info_schema()).optional()),
        // The single real tab returned by newTab.
        ("tab", browser_tab_summary_schema().optional()),
        // Returned by evaluate: the JSON-serialisable result of the page expression.
        ("value", unknown().optional()),
        // Returned by elementInfo: the element hit at the coordinates (the snapshot element
        // shape; omitted on a miss).
        ("element", browser_snapshot_element_schema().optional()),
        // Returned by getDialog: the current JS dialog; null without one.
        ("dialog", browser_dialog_schema().nullable().optional()),
        // The asynchronous WebView recording job; the temporary path of main is rewritten into a
        // workspace path after the host materialises it.
        ("recording", browser_recording_job_schema().optional()),
        (
            "error",
            object([
                ("code", browser_error_code_schema()),
                ("message", string()),
                ("sideEffect", enum_(&["none", "uncertain"]).optional()),
            ])
            .strict()
            .optional(),
        ),
        ("meta", browser_response_meta_schema().optional()),
        ("elapsedMs", number().nonnegative()),
    ])
    .strict()
}

/// The literal `mimeType: "image/png"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserImageMimeType {
    /// `"image/png"`
    #[default]
    #[serde(rename = "image/png")]
    ImagePng,
}

/// A screenshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandImage {
    /// The PNG bytes in base64.
    pub base64: String,
    /// Always `"image/png"`.
    pub mime_type: BrowserImageMimeType,
}

/// Whether a failed command may have had side effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserSideEffect {
    /// `"none"`
    None,
    /// `"uncertain"`
    Uncertain,
}

/// The structured error of a failed command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandError {
    /// The error code.
    pub code: BrowserErrorCode,
    /// The message.
    pub message: String,
    /// Whether side effects may have happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect: Option<BrowserSideEffect>,
}

/// The type inferred from [`browser_command_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCommandResult {
    /// Whether the command succeeded.
    pub ok: bool,
    /// The page state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<BrowserPageState>,
    /// The snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<BrowserSnapshot>,
    /// The screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<BrowserCommandImage>,
    /// The controlled tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<BrowserTabSummary>>,
    /// The unclaimed user tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_tabs: Option<Vec<BrowserUserTabInfo>>,
    /// The new tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<BrowserTabSummary>,
    /// The evaluation result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// The element at the coordinates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<BrowserSnapshotElement>,
    /// The current JS dialog (`null` without one).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub dialog: Maybe<BrowserDialog>,
    /// The recording job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<BrowserRecordingJob>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<BrowserCommandError>,
    /// The response metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BrowserResponseMeta>,
    /// How long the command took.
    pub elapsed_ms: f64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn results_round_trip() {
        let value = json!({
            "ok": false,
            "tabs": [{"tabId": "t", "url": "u", "title": "T",
                      "viewport": {"width": 800, "height": 600}, "lifecycle": "handoff"}],
            "dialog": null,
            "recording": {"id": "r", "status": "running", "phase": "capturing", "progress": 0.5,
                          "startedAt": 1, "updatedAt": 2.5},
            "error": {"code": "timeout", "message": "slow", "sideEffect": "uncertain"},
            "meta": {"browserUse": true, "backendType": "cdp", "browserId": "b",
                     "browserGeneration": 0, "openTabIds": ["t"]},
            "elapsedMs": 12.5
        });
        let parsed = browser_command_result_schema()
            .parse(&value)
            .expect("valid");
        let typed: BrowserCommandResult =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert!(typed.dialog.is_null());
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let mut bad = value;
        bad["meta"]["browserUse"] = json!(false);
        assert!(!browser_command_result_schema().safe_parse(&bad).success);
    }
}
