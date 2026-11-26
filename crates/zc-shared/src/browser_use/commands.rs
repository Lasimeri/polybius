//! Port of `packages/shared/src/browser-use/commands.ts`: the unified browser-use command
//! surface (`BrowserCommand`), the recording action DSL and the Playwright actions.
//!
//! The discriminated unions are tagged enums with their fields inline. The `browserViewportSet`
//! command extends the viewport input schema, so its parsed object lists `width` and `height`
//! before `method`; the serde form writes the tag first (same keys and values, different order).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string, unknown,
};

use super::command_metadata::BrowserViewportSize;
use super::command_metadata::browser_viewport_input_schema;
pub use super::command_metadata::{
    BrowserClientMode, BrowserCommandContext, BrowserCommandMethod, BrowserErrorCode,
    BrowserPageState, browser_client_mode_schema, browser_command_context_schema,
    browser_command_method_schema, browser_error_code_schema, browser_page_state_schema,
};

/// The mouse buttons.
pub fn browser_mouse_button_schema() -> Schema {
    enum_(&["left", "right", "middle"])
}

/// The type inferred from [`browser_mouse_button_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserMouseButton {
    /// `"left"`
    Left,
    /// `"right"`
    Right,
    /// `"middle"`
    Middle,
}

/// Keyboard modifiers; the executor maps them to the modifiers bit mask of CDP
/// dispatchMouse/KeyEvent.
pub fn browser_key_modifier_schema() -> Schema {
    enum_(&["Alt", "Control", "ControlOrMeta", "Meta", "Shift"])
}

/// The type inferred from [`browser_key_modifier_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserKeyModifier {
    /// `"Alt"`
    Alt,
    /// `"Control"`
    Control,
    /// `"ControlOrMeta"`
    ControlOrMeta,
    /// `"Meta"`
    Meta,
    /// `"Shift"`
    Shift,
}

/// A viewport point (for the cua coordinate path, elementInfo and drag; the coordinate system of
/// CDP Input).
pub fn browser_point_schema() -> Schema {
    object([("x", number()), ("y", number())]).strict()
}

/// The type inferred from [`browser_point_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserPoint {
    /// The x coordinate.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub x: f64,
    /// The y coordinate.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub y: f64,
}

fn browser_recording_duration_schema() -> Schema {
    number().int().nonnegative().max(90_000)
}

fn browser_recording_selector_schema() -> Schema {
    string().trim().min(1).max(2_000)
}

/// Recording in the built-in WebView accepts only a restricted action DSL; the recording entry
/// cannot be used to run arbitrary page scripts.
pub fn browser_recording_action_schema() -> Schema {
    let duration = browser_recording_duration_schema;
    let selector = browser_recording_selector_schema;
    discriminated_union(
        "type",
        vec![
            object([("type", literal("wait")), ("durationMs", duration())]).strict(),
            object([
                ("type", literal("click")),
                ("selector", selector().optional()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("button", browser_mouse_button_schema().optional()),
                ("doubleClick", boolean().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("type")),
                ("selector", selector()),
                ("text", string().max(100_000)),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("hover")),
                ("selector", selector().optional()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("durationMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("move")),
                ("x", number()),
                ("y", number()),
                ("durationMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("scroll")),
                ("deltaX", number().optional()),
                ("deltaY", number()),
                ("durationMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("scrollTo")),
                ("selector", selector().optional()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("durationMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("wheel")),
                ("deltaX", number().optional()),
                ("deltaY", number()),
                ("times", number().int().min(1).max(100).optional()),
                ("intervalMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("drag")),
                ("path", array(browser_point_schema()).min(2).max(200)),
                ("durationMs", duration().optional()),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
            object([
                ("type", literal("waitFor")),
                ("selector", selector()),
                (
                    "state",
                    enum_(&["attached", "detached", "visible", "hidden"]).optional(),
                ),
                (
                    "timeoutMs",
                    number().int().positive().max(30_000).optional(),
                ),
                ("delayAfterMs", duration().optional()),
            ])
            .strict(),
        ],
    )
}

/// The element states a wait can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserElementState {
    /// `"attached"`
    Attached,
    /// `"detached"`
    Detached,
    /// `"visible"`
    Visible,
    /// `"hidden"`
    Hidden,
}

/// The type inferred from [`browser_recording_action_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum BrowserRecordingAction {
    /// `type: "wait"`
    #[serde(rename = "wait")]
    Wait {
        /// How long to wait.
        duration_ms: u64,
    },
    /// `type: "click"`
    #[serde(rename = "click")]
    Click {
        /// The element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The button.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        /// Whether to double-click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        double_click: Option<bool>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "type"`
    #[serde(rename = "type")]
    Type {
        /// The element.
        selector: String,
        /// The text.
        text: String,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "hover"`
    #[serde(rename = "hover")]
    Hover {
        /// The element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The movement duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "move"`
    #[serde(rename = "move")]
    Move {
        /// The x coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        x: f64,
        /// The y coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        y: f64,
        /// The movement duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "scroll"`
    #[serde(rename = "scroll")]
    Scroll {
        /// The horizontal delta.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        delta_x: Option<f64>,
        /// The vertical delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        delta_y: f64,
        /// The scroll duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "scrollTo"`
    #[serde(rename = "scrollTo")]
    ScrollTo {
        /// The element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The scroll duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "wheel"`
    #[serde(rename = "wheel")]
    Wheel {
        /// The horizontal delta.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        delta_x: Option<f64>,
        /// The vertical delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        delta_y: f64,
        /// How many wheel events.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        times: Option<u64>,
        /// The interval between events.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interval_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "drag"`
    #[serde(rename = "drag")]
    Drag {
        /// The path (2 to 200 points).
        path: Vec<BrowserPoint>,
        /// The drag duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
    /// `type: "waitFor"`
    #[serde(rename = "waitFor")]
    WaitFor {
        /// The element.
        selector: String,
        /// The state to wait for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserElementState>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
        /// The pause afterwards.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_after_ms: Option<u64>,
    },
}

/// The options of a recording.
pub fn browser_recording_options_schema() -> Schema {
    object([
        ("viewport", browser_viewport_input_schema().optional()),
        ("fps", number().int().min(1).max(60).optional()),
        ("jpegQuality", number().int().min(1).max(100).optional()),
        (
            "maxDurationMs",
            number().int().min(1_000).max(90_000).optional(),
        ),
        ("settleMs", browser_recording_duration_schema().optional()),
        ("showCursor", boolean().optional()),
        (
            "actions",
            array(browser_recording_action_schema()).max(500).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`browser_recording_options_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRecordingOptions {
    /// The viewport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<BrowserViewportSize>,
    /// Frames per second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u64>,
    /// The JPEG quality.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jpeg_quality: Option<u64>,
    /// The longest recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_ms: Option<u64>,
    /// The settle time before recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settle_ms: Option<u64>,
    /// Whether to draw the cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_cursor: Option<bool>,
    /// The scripted actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<BrowserRecordingAction>>,
}

fn browser_recording_output_path_schema() -> Schema {
    string()
        .trim()
        .min(1)
        .max(2_000)
        .refine(
            |value| {
                let value = value.as_str().unwrap_or_default();
                let mut chars = value.chars();
                let first = chars.next();
                let second = chars.next();
                let third = chars.next();
                let absolute = matches!(first, Some('/' | '\\'));
                let drive = first.is_some_and(|char| char.is_ascii_alphabetic())
                    && second == Some(':')
                    && matches!(third, Some('/' | '\\'));
                !absolute && !drive
            },
            "recording outputPath must be relative to the workspace",
        )
        .refine(
            |value| {
                !split_path_segments(value.as_str().unwrap_or_default())
                    .iter()
                    .any(|segment| *segment == ".." || *segment == "." || segment.is_empty())
            },
            "recording outputPath cannot escape the workspace",
        )
        .refine(
            |value| {
                value
                    .as_str()
                    .unwrap_or_default()
                    .to_lowercase()
                    .ends_with(".webm")
            },
            "recording outputPath must end with .webm",
        )
}

/// `value.split(/[\\/]+/u)`.
fn split_path_segments(value: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0;
    let mut in_separator = false;
    for (index, char) in value.char_indices() {
        let separator = char == '/' || char == '\\';
        if separator && !in_separator {
            segments.push(&value[start..index]);
        }
        if !separator && in_separator {
            start = index;
        }
        in_separator = separator;
    }
    segments.push(if in_separator { "" } else { &value[start..] });
    segments
}

/// The terminal operations of a Playwright locator that can cross processes. The builder only
/// composes selectors inside the agent.
pub fn browser_playwright_locator_operation_schema() -> Schema {
    enum_(&[
        "allTextContents",
        "click",
        "count",
        "dblclick",
        "downloadMedia",
        "evaluate",
        "fill",
        "getAttribute",
        "innerText",
        "isEnabled",
        "isVisible",
        "press",
        "selectOption",
        "setChecked",
        "textContent",
        "waitFor",
    ])
}

/// The type inferred from [`browser_playwright_locator_operation_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserPlaywrightLocatorOperation {
    /// `"allTextContents"`
    AllTextContents,
    /// `"click"`
    Click,
    /// `"count"`
    Count,
    /// `"dblclick"`
    Dblclick,
    /// `"downloadMedia"`
    DownloadMedia,
    /// `"evaluate"`
    Evaluate,
    /// `"fill"`
    Fill,
    /// `"getAttribute"`
    GetAttribute,
    /// `"innerText"`
    InnerText,
    /// `"isEnabled"`
    IsEnabled,
    /// `"isVisible"`
    IsVisible,
    /// `"press"`
    Press,
    /// `"selectOption"`
    SelectOption,
    /// `"setChecked"`
    SetChecked,
    /// `"textContent"`
    TextContent,
    /// `"waitFor"`
    WaitFor,
}

/// The Playwright keyboard modifiers.
pub fn browser_playwright_modifier_schema() -> Schema {
    enum_(&["Alt", "Control", "ControlOrMeta", "Meta", "Shift"])
}

/// The type inferred from [`browser_playwright_modifier_schema`] (the same values as
/// [`BrowserKeyModifier`]).
pub type BrowserPlaywrightModifier = BrowserKeyModifier;

fn browser_playwright_timeout_schema() -> Schema {
    number().int().positive().optional()
}

fn browser_playwright_select_option_schema() -> Schema {
    object([
        ("value", string().optional()),
        ("label", string().optional()),
        ("index", number().int().nonnegative().optional()),
    ])
    .strict()
    .refine(
        |selection| {
            ["value", "label", "index"]
                .iter()
                .any(|key| selection.get(*key).is_some())
        },
        "Select option requires value, label, or index",
    )
}

/// One option selection of `selectOption`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPlaywrightSelectOption {
    /// By value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// By label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// By index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

/// The public Playwright operations use a backend-independent message shape, told apart by
/// `name` and `operation`, so the extension and CDP adapters reuse one contract.
pub fn browser_playwright_action_schema() -> Schema {
    let timeout = browser_playwright_timeout_schema;
    discriminated_union(
        "name",
        vec![
            object([("name", literal("domSnapshot"))]).strict(),
            object([
                ("name", literal("elementInfo")),
                ("x", number()),
                ("y", number()),
                ("includeNonInteractable", boolean().optional()),
            ])
            .strict(),
            object([
                ("name", literal("elementScreenshot")),
                ("x", number()),
                ("y", number()),
                ("includeNonInteractable", boolean().optional()),
            ])
            .strict(),
            object([
                ("name", literal("evaluate")),
                ("expression", string().min(1)),
                ("expressionKind", enum_(&["string", "function"])),
                ("arg", unknown().optional()),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("waitForLoadState")),
                (
                    "state",
                    enum_(&["load", "domcontentloaded", "networkidle"]).optional(),
                ),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("waitForURL")),
                ("url", string().min(1)),
                (
                    "waitUntil",
                    enum_(&["load", "domcontentloaded", "networkidle", "commit"]).optional(),
                ),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("waitForEvent")),
                ("event", enum_(&["download", "filechooser"])),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("downloadPath")),
                ("downloadId", string().min(1)),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("fileChooserSetFiles")),
                ("fileChooserId", string().min(1)),
                ("files", array(string()).min(1)),
                ("timeoutMs", timeout()),
            ])
            .strict(),
            object([
                ("name", literal("locator")),
                ("selector", string().min(1)),
                ("operation", browser_playwright_locator_operation_schema()),
                ("value", unknown().optional()),
                ("arg", unknown().optional()),
                ("expression", string().min(1).optional()),
                ("expressionKind", enum_(&["string", "function"]).optional()),
                ("attribute", string().min(1).optional()),
                ("checked", boolean().optional()),
                ("replace", boolean().optional()),
                ("force", boolean().optional()),
                ("button", browser_mouse_button_schema().optional()),
                (
                    "modifiers",
                    array(browser_playwright_modifier_schema()).optional(),
                ),
                (
                    "state",
                    enum_(&["attached", "detached", "visible", "hidden"]).optional(),
                ),
                (
                    "selections",
                    array(browser_playwright_select_option_schema())
                        .min(1)
                        .optional(),
                ),
                ("timeoutMs", timeout()),
            ])
            .strict(),
        ],
    )
}

/// How an evaluated expression is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserExpressionKind {
    /// `"string"`
    String,
    /// `"function"`
    Function,
}

/// The load states of `waitForLoadState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserLoadState {
    /// `"load"`
    Load,
    /// `"domcontentloaded"`
    Domcontentloaded,
    /// `"networkidle"`
    Networkidle,
}

/// The `waitUntil` of `waitForURL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserWaitUntil {
    /// `"load"`
    Load,
    /// `"domcontentloaded"`
    Domcontentloaded,
    /// `"networkidle"`
    Networkidle,
    /// `"commit"`
    Commit,
}

/// The events of `waitForEvent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserPageEvent {
    /// `"download"`
    Download,
    /// `"filechooser"`
    Filechooser,
}

/// The type inferred from [`browser_playwright_action_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all_fields = "camelCase")]
pub enum BrowserPlaywrightAction {
    /// `name: "domSnapshot"`
    #[serde(rename = "domSnapshot")]
    DomSnapshot,
    /// `name: "elementInfo"`
    #[serde(rename = "elementInfo")]
    ElementInfo {
        /// The x coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        x: f64,
        /// The y coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        y: f64,
        /// Whether non-interactable elements count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_non_interactable: Option<bool>,
    },
    /// `name: "elementScreenshot"`
    #[serde(rename = "elementScreenshot")]
    ElementScreenshot {
        /// The x coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        x: f64,
        /// The y coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        y: f64,
        /// Whether non-interactable elements count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_non_interactable: Option<bool>,
    },
    /// `name: "evaluate"`
    #[serde(rename = "evaluate")]
    Evaluate {
        /// The expression.
        expression: String,
        /// How it is written.
        expression_kind: BrowserExpressionKind,
        /// The argument.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg: Option<Value>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "waitForLoadState"`
    #[serde(rename = "waitForLoadState")]
    WaitForLoadState {
        /// The load state.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserLoadState>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "waitForURL"`
    #[serde(rename = "waitForURL")]
    WaitForUrl {
        /// The URL.
        url: String,
        /// When navigation counts as done.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_until: Option<BrowserWaitUntil>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "waitForEvent"`
    #[serde(rename = "waitForEvent")]
    WaitForEvent {
        /// The event.
        event: BrowserPageEvent,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "downloadPath"`
    #[serde(rename = "downloadPath")]
    DownloadPath {
        /// The download.
        download_id: String,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "fileChooserSetFiles"`
    #[serde(rename = "fileChooserSetFiles")]
    FileChooserSetFiles {
        /// The file chooser.
        file_chooser_id: String,
        /// The files (at least one).
        files: Vec<String>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    /// `name: "locator"`
    #[serde(rename = "locator")]
    Locator {
        /// The selector.
        selector: String,
        /// The operation.
        operation: BrowserPlaywrightLocatorOperation,
        /// The value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
        /// The argument.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg: Option<Value>,
        /// The expression.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expression: Option<String>,
        /// How the expression is written.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expression_kind: Option<BrowserExpressionKind>,
        /// The attribute.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attribute: Option<String>,
        /// The checked state.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
        /// Whether to replace.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replace: Option<bool>,
        /// Whether to force.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        force: Option<bool>,
        /// The button.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserPlaywrightModifier>>,
        /// The state to wait for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<BrowserElementState>,
        /// The option selections.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selections: Option<Vec<BrowserPlaywrightSelectOption>>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
}

/// The unified command surface: the backend knows only this one discriminated union.
///
/// tabId (optional): the agent object model uses it to address a specific controlled tab
/// (including tabs a human opened). Absent means the session's default view. The manager
/// resolves the key of the controlled view as `command.tabId ?? key`.
pub fn browser_command_schema() -> Schema {
    let tab = || string().optional();
    let reference = || string().min(1).optional();
    let modifiers = || array(browser_key_modifier_schema()).optional();
    discriminated_union(
        "method",
        vec![
            object([
                ("method", literal("navigate")),
                ("url", string().min(1)),
                ("tabId", tab()),
            ])
            .strict(),
            object([("method", literal("back")), ("tabId", tab())]).strict(),
            object([("method", literal("forward")), ("tabId", tab())]).strict(),
            object([("method", literal("reload")), ("tabId", tab())]).strict(),
            object([
                ("method", literal("snapshot")),
                ("maxElements", number().int().positive().optional()),
                ("includeHidden", boolean().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("click")),
                // ref (a snapshot handle) or coordinates (x,y): ref locates the dom_cua way,
                // (x,y) by cua visual coordinates.
                ("ref", reference()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("button", browser_mouse_button_schema().optional()),
                ("doubleClick", boolean().optional()),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("fill")),
                ("ref", string().min(1)),
                ("value", string()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("type")),
                ("ref", reference()),
                ("text", string()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("press")),
                ("key", string().min(1)),
                ("ref", reference()),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            // CUA key combination: keys is one combination, and the per-key down/up order must
            // be kept, never collapsed into the last key plus a bit mask.
            object([
                ("method", literal("cuaKeypress")),
                ("keys", array(string().min(1)).min(1)),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("scroll")),
                ("ref", reference()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            // CUA scroll: the viewport anchor and the scroll delta are two coordinate sets, and
            // modifiers may come along.
            object([
                ("method", literal("cuaScroll")),
                ("x", number()),
                ("y", number()),
                ("scrollX", number()),
                ("scrollY", number()),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            // DOM CUA scroll: without nodeId it scrolls from the viewport center, with it from
            // the node's center.
            object([
                ("method", literal("domCuaScroll")),
                ("nodeId", reference()),
                ("scrollX", number()),
                ("scrollY", number()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("screenshot")),
                ("ref", reference()),
                ("fullPage", boolean().optional()),
                // Area screenshot: the clip of CDP Page.captureScreenshot (viewport CSS px).
                // Exclusive with fullPage.
                (
                    "clip",
                    object([
                        ("x", number()),
                        ("y", number()),
                        ("width", number().positive()),
                        ("height", number().positive()),
                    ])
                    .strict()
                    .optional(),
                ),
                ("tabId", tab()),
            ])
            .strict(),
            object([("method", literal("getState")), ("tabId", tab())]).strict(),
            // hover: moves the mouse to an element (ref) or coordinates (x,y) for the hover
            // state (a cua move, or a move after dom_cua locating).
            object([
                ("method", literal("hover")),
                ("ref", reference()),
                ("x", number().optional()),
                ("y", number().optional()),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            // select: selects one or more options of a <select> (by value or visible text).
            object([
                ("method", literal("select")),
                ("ref", string().min(1)),
                ("values", array(string()).min(1)),
                ("tabId", tab()),
            ])
            .strict(),
            // check: sets the checked state of a checkbox or radio (checked defaults to true).
            object([
                ("method", literal("check")),
                ("ref", string().min(1)),
                ("checked", boolean().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            // drag: from a start (fromRef or from{x,y}) to an end (toRef or to{x,y}), a mouse
            // drag synthesised through CDP Input.
            object([
                ("method", literal("drag")),
                ("fromRef", reference()),
                ("toRef", reference()),
                ("from", browser_point_schema().optional()),
                ("to", browser_point_schema().optional()),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            // CUA drag: the full path is the public contract; the backend must send every point,
            // not only the ends.
            object([
                ("method", literal("cuaDrag")),
                ("path", array(browser_point_schema()).min(1)),
                ("modifiers", modifiers()),
                ("tabId", tab()),
            ])
            .strict(),
            // elementInfo: for viewport coordinates (x,y), looks up the element hit there
            // (role, name, rect, selector), linking the visual and the structural view.
            object([
                ("method", literal("elementInfo")),
                ("x", number()),
                ("y", number()),
                ("tabId", tab()),
            ])
            .strict(),
            // evaluate: runs a JS expression in the page scope and returns a JSON-serialisable
            // result.
            object([
                ("method", literal("evaluate")),
                ("expression", string().min(1)),
                ("tabId", tab()),
            ])
            .strict(),
            // getDialog: reads the current JS dialog (alert, confirm, prompt, beforeunload);
            // dialog=null when there is none.
            object([("method", literal("getDialog")), ("tabId", tab())]).strict(),
            // handleDialog: accepts or dismisses the current JS dialog; a prompt may carry
            // promptText.
            object([
                ("method", literal("handleDialog")),
                ("accept", boolean()),
                ("promptText", string().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("waitFor")),
                ("selector", reference()),
                ("text", reference()),
                ("textGone", reference()),
                ("timeoutMs", number().int().positive().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            // PlaywrightAPI.waitForTimeout: a fixed wait accepts only non-negative integers; 0
            // yields one timer tick.
            object([
                ("method", literal("playwrightWaitForTimeout")),
                ("timeoutMs", number().int().nonnegative()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("playwright")),
                ("action", browser_playwright_action_schema()),
                ("tabId", tab()),
            ])
            .strict(),
            object([("method", literal("capabilities")), ("tabId", tab())]).strict(),
            object([("method", literal("browserVisibilityGet"))]).strict(),
            object([
                ("method", literal("browserVisibilitySet")),
                ("visible", boolean()),
            ])
            .strict(),
            browser_viewport_input_schema()
                .extend([("method", literal("browserViewportSet")), ("tabId", tab())])
                .strict(),
            object([
                ("method", literal("browserViewportReset")),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("recordingStart")),
                ("options", browser_recording_options_schema().optional()),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("recordingStatus")),
                ("recordingId", string().trim().min(1)),
                (
                    "outputPath",
                    browser_recording_output_path_schema().optional(),
                ),
                ("tabId", tab()),
            ])
            .strict(),
            object([
                ("method", literal("recordingCancel")),
                ("recordingId", string().trim().min(1)),
                ("tabId", tab()),
            ])
            .strict(),
            // The backend activation step of tabs.get(id): checks and updates the selected tab
            // of that scope; the renderer decides between foreground display and background
            // recording.
            object([
                ("method", literal("activateTab")),
                ("tabId", string().min(1)),
            ])
            .strict(),
            object([("method", literal("newTab"))]).strict(),
            object([("method", literal("listUserTabs"))]).strict(),
            object([("method", literal("claimTab")), ("tabId", string().min(1))]).strict(),
            object([
                ("method", literal("finalizeTabs")),
                (
                    "keep",
                    array(
                        object([
                            ("tabId", string().min(1)),
                            ("status", enum_(&["handoff", "deliverable"])),
                        ])
                        .strict(),
                    ),
                ),
            ])
            .strict(),
            object([
                ("method", literal("markDeliverable")),
                ("tabId", string().min(1)),
            ])
            .strict(),
            object([
                ("method", literal("markHandoff")),
                ("tabId", string().min(1)),
            ])
            .strict(),
            object([
                ("method", literal("nameSession")),
                ("name", string().trim().min(1)),
            ])
            .strict(),
            object([
                ("method", literal("finalize")),
                ("tabId", tab()),
                ("deliverable", boolean().optional()),
            ])
            .strict(),
            object([
                ("method", literal("turnEnded")),
                ("turnId", string().min(1).optional()),
            ])
            .strict(),
            // closeTabs: also closes the session's tabs (including those released back to it).
            // Only for sessions that never come back to claim them: dwf subagents
            // (docs/browser-use/2026-07-14-browser-tab-conversation-isolation-spec.md section
            // 2.3).
            object([
                ("method", literal("closeSession")),
                ("closeTabs", boolean().optional()),
            ])
            .strict(),
            object([
                ("method", literal("cancelRequest")),
                ("requestId", string().min(1)),
            ])
            .strict(),
            // close: closes the given controlled tab (absent tabId = the current tab). The
            // manager handles it: detach, then tell the renderer to unload the webview.
            object([("method", literal("close")), ("tabId", tab())]).strict(),
            // list: lists the summaries of all controlled tabs of the current session window.
            // The manager intercepts it and returns result.tabs.
            object([("method", literal("list"))]).strict(),
        ],
    )
}

/// The screenshot clip in viewport CSS px.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrowserScreenshotClip {
    /// The left edge.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub x: f64,
    /// The top edge.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub y: f64,
    /// The width.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub width: f64,
    /// The height.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub height: f64,
}

/// The status a kept tab ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserFinalizeTabStatus {
    /// `"handoff"`
    Handoff,
    /// `"deliverable"`
    Deliverable,
}

/// One kept tab of `finalizeTabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserFinalizeTab {
    /// The tab.
    pub tab_id: String,
    /// How it is kept.
    pub status: BrowserFinalizeTabStatus,
}

/// The type inferred from [`browser_command_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all_fields = "camelCase")]
pub enum BrowserCommand {
    /// `method: "navigate"`
    #[serde(rename = "navigate")]
    Navigate {
        /// The URL.
        url: String,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "back"`
    #[serde(rename = "back")]
    Back {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "forward"`
    #[serde(rename = "forward")]
    Forward {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "reload"`
    #[serde(rename = "reload")]
    Reload {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "snapshot"`
    #[serde(rename = "snapshot")]
    Snapshot {
        /// The most elements.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_elements: Option<u64>,
        /// Whether hidden elements are included.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_hidden: Option<bool>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "click"`
    #[serde(rename = "click")]
    Click {
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The button.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<BrowserMouseButton>,
        /// Whether to double-click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        double_click: Option<bool>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "fill"`
    #[serde(rename = "fill")]
    Fill {
        /// The snapshot handle.
        #[serde(rename = "ref")]
        ref_: String,
        /// The value.
        value: String,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "type"`
    #[serde(rename = "type")]
    Type {
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// The text.
        text: String,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "press"`
    #[serde(rename = "press")]
    Press {
        /// The key.
        key: String,
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "cuaKeypress"`
    #[serde(rename = "cuaKeypress")]
    CuaKeypress {
        /// One key combination, in press order.
        keys: Vec<String>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "scroll"`
    #[serde(rename = "scroll")]
    Scroll {
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "cuaScroll"`
    #[serde(rename = "cuaScroll")]
    CuaScroll {
        /// The anchor x.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        x: f64,
        /// The anchor y.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        y: f64,
        /// The horizontal delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        scroll_x: f64,
        /// The vertical delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        scroll_y: f64,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "domCuaScroll"`
    #[serde(rename = "domCuaScroll")]
    DomCuaScroll {
        /// The node to scroll from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
        /// The horizontal delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        scroll_x: f64,
        /// The vertical delta.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        scroll_y: f64,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "screenshot"`
    #[serde(rename = "screenshot")]
    Screenshot {
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// Whether to capture the full page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        full_page: Option<bool>,
        /// The area.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clip: Option<BrowserScreenshotClip>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "getState"`
    #[serde(rename = "getState")]
    GetState {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "hover"`
    #[serde(rename = "hover")]
    Hover {
        /// The snapshot handle.
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        /// The x coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        x: Option<f64>,
        /// The y coordinate.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "crate::zcode_task_types_core::js_number_opt"
        )]
        y: Option<f64>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "select"`
    #[serde(rename = "select")]
    Select {
        /// The snapshot handle.
        #[serde(rename = "ref")]
        ref_: String,
        /// The values or visible texts.
        values: Vec<String>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "check"`
    #[serde(rename = "check")]
    Check {
        /// The snapshot handle.
        #[serde(rename = "ref")]
        ref_: String,
        /// The checked state (true by default).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "drag"`
    #[serde(rename = "drag")]
    Drag {
        /// The start element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ref: Option<String>,
        /// The end element.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_ref: Option<String>,
        /// The start point.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<BrowserPoint>,
        /// The end point.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<BrowserPoint>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "cuaDrag"`
    #[serde(rename = "cuaDrag")]
    CuaDrag {
        /// The full path.
        path: Vec<BrowserPoint>,
        /// The modifiers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifiers: Option<Vec<BrowserKeyModifier>>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "elementInfo"`
    #[serde(rename = "elementInfo")]
    ElementInfo {
        /// The x coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        x: f64,
        /// The y coordinate.
        #[serde(with = "crate::zcode_task_types_core::js_number")]
        y: f64,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "evaluate"`
    #[serde(rename = "evaluate")]
    Evaluate {
        /// The expression.
        expression: String,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "getDialog"`
    #[serde(rename = "getDialog")]
    GetDialog {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "handleDialog"`
    #[serde(rename = "handleDialog")]
    HandleDialog {
        /// Whether to accept.
        accept: bool,
        /// The prompt text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt_text: Option<String>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "waitFor"`
    #[serde(rename = "waitFor")]
    WaitFor {
        /// The selector.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selector: Option<String>,
        /// The text to appear.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// The text to disappear.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_gone: Option<String>,
        /// The timeout.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "playwrightWaitForTimeout"`
    #[serde(rename = "playwrightWaitForTimeout")]
    PlaywrightWaitForTimeout {
        /// The wait.
        timeout_ms: u64,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "playwright"`
    #[serde(rename = "playwright")]
    Playwright {
        /// The action.
        action: BrowserPlaywrightAction,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "capabilities"`
    #[serde(rename = "capabilities")]
    Capabilities {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "browserVisibilityGet"`
    #[serde(rename = "browserVisibilityGet")]
    BrowserVisibilityGet,
    /// `method: "browserVisibilitySet"`
    #[serde(rename = "browserVisibilitySet")]
    BrowserVisibilitySet {
        /// Whether the browser is visible.
        visible: bool,
    },
    /// `method: "browserViewportSet"`
    #[serde(rename = "browserViewportSet")]
    BrowserViewportSet {
        /// The width in CSS px.
        width: i64,
        /// The height in CSS px.
        height: i64,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "browserViewportReset"`
    #[serde(rename = "browserViewportReset")]
    BrowserViewportReset {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "recordingStart"`
    #[serde(rename = "recordingStart")]
    RecordingStart {
        /// The recording options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<BrowserRecordingOptions>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "recordingStatus"`
    #[serde(rename = "recordingStatus")]
    RecordingStatus {
        /// The recording.
        recording_id: String,
        /// The workspace-relative `.webm` path to save to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_path: Option<String>,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "recordingCancel"`
    #[serde(rename = "recordingCancel")]
    RecordingCancel {
        /// The recording.
        recording_id: String,
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "activateTab"`
    #[serde(rename = "activateTab")]
    ActivateTab {
        /// The tab.
        tab_id: String,
    },
    /// `method: "newTab"`
    #[serde(rename = "newTab")]
    NewTab,
    /// `method: "listUserTabs"`
    #[serde(rename = "listUserTabs")]
    ListUserTabs,
    /// `method: "claimTab"`
    #[serde(rename = "claimTab")]
    ClaimTab {
        /// The tab.
        tab_id: String,
    },
    /// `method: "finalizeTabs"`
    #[serde(rename = "finalizeTabs")]
    FinalizeTabs {
        /// The tabs to keep.
        keep: Vec<BrowserFinalizeTab>,
    },
    /// `method: "markDeliverable"`
    #[serde(rename = "markDeliverable")]
    MarkDeliverable {
        /// The tab.
        tab_id: String,
    },
    /// `method: "markHandoff"`
    #[serde(rename = "markHandoff")]
    MarkHandoff {
        /// The tab.
        tab_id: String,
    },
    /// `method: "nameSession"`
    #[serde(rename = "nameSession")]
    NameSession {
        /// The session name.
        name: String,
    },
    /// `method: "finalize"`
    #[serde(rename = "finalize")]
    Finalize {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
        /// Whether the tab is a deliverable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deliverable: Option<bool>,
    },
    /// `method: "turnEnded"`
    #[serde(rename = "turnEnded")]
    TurnEnded {
        /// The turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_id: Option<String>,
    },
    /// `method: "closeSession"`
    #[serde(rename = "closeSession")]
    CloseSession {
        /// Whether the session's tabs close too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        close_tabs: Option<bool>,
    },
    /// `method: "cancelRequest"`
    #[serde(rename = "cancelRequest")]
    CancelRequest {
        /// The request.
        request_id: String,
    },
    /// `method: "close"`
    #[serde(rename = "close")]
    Close {
        /// The controlled tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab_id: Option<String>,
    },
    /// `method: "list"`
    #[serde(rename = "list")]
    List,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn command_round_trip(value: Value) -> BrowserCommand {
        let parsed = browser_command_schema()
            .parse(&value)
            .expect("valid command");
        let typed: BrowserCommand = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        let mut expected = parsed;
        let mut actual = serde_json::to_value(&typed).expect("serializes");
        if let (Some(expected), Some(actual)) = (expected.as_object_mut(), actual.as_object_mut()) {
            expected.sort_keys();
            actual.sort_keys();
        }
        assert_eq!(actual, expected);
        typed
    }

    #[test]
    fn commands_round_trip() {
        let commands = [
            json!({"method": "click", "ref": "e1", "button": "right", "modifiers": ["Shift"]}),
            json!({"method": "cuaScroll", "x": 1, "y": 2.5, "scrollX": 0, "scrollY": 100}),
            json!({"method": "screenshot", "clip": {"x": 0, "y": 0, "width": 10, "height": 5}}),
            json!({"method": "browserViewportSet", "width": 800, "height": 600, "tabId": "t"}),
            json!({"method": "finalizeTabs", "keep": [{"tabId": "t", "status": "handoff"}]}),
            json!({"method": "list"}),
            json!({"method": "type", "text": "hi"}),
            json!({"method": "playwright", "action": {
                "name": "locator", "selector": "#a", "operation": "selectOption",
                "selections": [{"index": 0}], "modifiers": ["ControlOrMeta"]
            }}),
            json!({"method": "recordingStart", "options": {
                "fps": 30, "actions": [
                    {"type": "type", "selector": " #q ", "text": "x"},
                    {"type": "drag", "path": [{"x": 0, "y": 0}, {"x": 1, "y": 1}]},
                    {"type": "waitFor", "selector": "#r", "state": "visible", "timeoutMs": 10}
                ]
            }}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "out/a.WEBM"}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a//b.webm"}),
        ];
        for value in commands {
            command_round_trip(value);
        }
    }

    #[test]
    fn rejects_invalid_commands() {
        let rejected = [
            json!({"method": "browserViewportSet", "width": 100, "height": 600}),
            json!({"method": "cuaKeypress", "keys": []}),
            json!({"method": "list", "tabId": "t"}),
            json!({"method": "playwright", "action": {"name": "locator", "selector": "#a",
                   "operation": "selectOption", "selections": [{}]}}),
            json!({"method": "recordingStart", "options": {"actions": [{"type": "eval"}]}}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "/abs/a.webm"}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "C:\\a.webm"}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a/../b.webm"}),
            // `split(/[\\/]+/u)` merges repeated separators, so "a//b.webm" is accepted by the
            // TypeScript (pinned by lanes/q1/pin_recording_path.ts) and sits in the round trip
            // list; a "." segment or a trailing separator is what the segment rule rejects.
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a/./b.webm"}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a/b/"}),
            json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a/b.mp4"}),
            json!({"method": "unknown"}),
        ];
        for value in rejected {
            assert!(
                !browser_command_schema().safe_parse(&value).success,
                "{value}"
            );
        }
        let error = browser_command_schema()
            .parse(&json!({"method": "recordingStatus", "recordingId": "r", "outputPath": "a.mp4"}))
            .expect_err("wrong extension");
        assert!(
            error
                .to_string()
                .contains("recording outputPath must end with .webm")
        );
    }

    #[test]
    fn splits_paths_like_javascript() {
        assert_eq!(split_path_segments("a//b\\c"), ["a", "b", "c"]);
        assert_eq!(split_path_segments("a/"), ["a", ""]);
        assert_eq!(split_path_segments("a"), ["a"]);
    }
}
