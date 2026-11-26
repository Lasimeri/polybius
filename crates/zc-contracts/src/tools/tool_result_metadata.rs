//! Port of `apps/zcode-cli/packages/contracts/src/tools/tool-result-metadata.ts`: the tool result
//! display payloads (the bounded, persisted projection a tool result card is drawn from), the
//! serialization metadata and the completed tool part metadata, with the scrubbing parse entry
//! points every reader goes through.
//!
//! Differences from the TypeScript:
//! - `ToolResultDisplayPayload` is an enum tagged by `kind`; the payload structs do not hold
//!   `kind`. The schemas include it, and validation always goes through the schemas.
//! - Schema constants are functions.
//! - The MCP Apps constants come from `zc_shared::mcp_apps::contract` (contracts used zod 3 and
//!   rewrote the shared schema by hand; the bounds are the same constants).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::js_regex::JsRegex;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string, union,
};
use zc_shared::mcp_apps::contract::{
    MCP_APPS_CONTENT_MAX_BYTES, MCP_APPS_RESOURCE_URI_MAX_CHARS,
    MCP_APPS_STRUCTURED_CONTENT_MAX_BYTES, MCP_APPS_SURFACE_ID_MAX_CHARS,
    MCP_APPS_SURFACE_ID_PATTERN, MCP_APPS_WIDGET_META_MAX_BYTES,
};
use zc_shared::official_mcp_tool_error::{OFFICIAL_MCP_TOOL_ERROR_CODES, OfficialMcpToolErrorCode};

use super::contract::True;
use super::create_workflow::{
    CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS, CreateWorkflowCausalityGraph,
    CreateWorkflowToolResultDisplayDiagnostic, create_workflow_causality_graph_schema,
    create_workflow_tool_result_display_diagnostic_schema,
};
use super::tool_search::{PersistedToolSearchContentItem, persisted_tool_search_content_schema};
use super::workflow_observation_display::{
    EvalWorkflowSnippetToolResultDisplayPayload, GetWorkflowRunToolResultDisplayPayload,
    ListModelsToolResultDisplayPayload, ListWorkflowRunsToolResultDisplayPayload,
    ResumeWorkflowRunToolResultDisplayPayload, SavedWorkflowListToolResultDisplayPayload,
    eval_workflow_snippet_tool_result_display_payload_schema,
    get_workflow_run_tool_result_display_payload_schema,
    list_models_tool_result_display_payload_schema,
    list_workflow_runs_tool_result_display_payload_schema,
    resume_workflow_run_tool_result_display_payload_schema,
    saved_workflow_list_tool_result_display_payload_schema,
};
use crate::tools::contract::ToolResultBudgetStrategy;

/// The schema version of completed tool part metadata.
pub const COMPLETED_TOOL_PART_METADATA_SCHEMA_VERSION: i64 = 1;
/// The character bound of a task output status.
pub const TASK_OUTPUT_DISPLAY_MAX_STATUS_CHARS: usize = 64;
/// The character bound of a task output.
pub const TASK_OUTPUT_DISPLAY_MAX_OUTPUT_CHARS: usize = 2_000;
/// The character bound of MCP server and tool names.
pub const MCP_TOOL_DISPLAY_MAX_NAME_CHARS: usize = 256;
/// The character bound of an MCP tool description.
pub const MCP_TOOL_DISPLAY_MAX_DESCRIPTION_CHARS: usize = 4 * 1024;
/// The `_meta` key of the CUA target app display.
pub const CUA_TARGET_APP_DISPLAY_META_KEY: &str = "zcode.cua/target-app-display-v1";

/// The literal `1` of `schemaVersion` fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SchemaVersion1;

impl Serialize for SchemaVersion1 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(1)
    }
}

impl<'de> Deserialize<'de> for SchemaVersion1 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if f64::deserialize(deserializer)? == 1.0 {
            Ok(SchemaVersion1)
        } else {
            Err(serde::de::Error::custom("expected schemaVersion 1"))
        }
    }
}

/// `applicationIconLocatorSchema`.
pub fn application_icon_locator_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("darwin-bundle-id")),
                ("value", string().trim().min(1).max(512)),
            ])
            .strict(),
            object([
                ("kind", literal("windows-executable-path")),
                ("value", string().trim().min(1).max(32_768)),
            ])
            .strict(),
            object([
                ("kind", literal("windows-aumid")),
                ("value", string().trim().min(1).max(512)),
            ])
            .strict(),
        ],
    )
}

/// Where a platform service finds an application icon (`ApplicationIconLocator`).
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

/// `cuaTargetAppDisplaySchema`.
pub fn cua_target_app_display_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("displayName", string().trim().min(1).max(512).optional()),
        (
            "iconLocators",
            array(application_icon_locator_schema()).max(3),
        ),
    ])
    .strict()
}

/// The target app of a computer-use call (`CuaTargetAppDisplay`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaTargetAppDisplay {
    /// Always 1.
    pub schema_version: SchemaVersion1,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Up to three icon locators.
    pub icon_locators: Vec<ApplicationIconLocator>,
}

/// `cuaRequestAccessStatusDisplaySchema`.
pub fn cua_request_access_status_display_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("platform", literal("darwin")),
        ("grantOwner", string().trim().min(1).max(512)),
        ("accessibility", enum_(&["granted", "stale", "denied"])),
        ("screenRecording", enum_(&["granted", "denied", "unknown"])),
    ])
    .strict()
}

/// The platform of an access status: only `"darwin"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CuaPlatform {
    /// macOS.
    #[serde(rename = "darwin")]
    Darwin,
}

/// The accessibility permission state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CuaAccessibilityStatus {
    /// Granted.
    #[serde(rename = "granted")]
    Granted,
    /// Granted to an old binary.
    #[serde(rename = "stale")]
    Stale,
    /// Denied.
    #[serde(rename = "denied")]
    Denied,
}

/// The screen recording permission state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CuaScreenRecordingStatus {
    /// Granted.
    #[serde(rename = "granted")]
    Granted,
    /// Denied.
    #[serde(rename = "denied")]
    Denied,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// The macOS permission state of computer use (`CuaRequestAccessStatusDisplay`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaRequestAccessStatusDisplay {
    /// Always 1.
    pub schema_version: SchemaVersion1,
    /// Always `darwin`.
    pub platform: CuaPlatform,
    /// The app that owns the grant.
    pub grant_owner: String,
    /// Accessibility.
    pub accessibility: CuaAccessibilityStatus,
    /// Screen recording.
    pub screen_recording: CuaScreenRecordingStatus,
}

/// `toolResultDisplayDiffHunkSchema`.
pub fn tool_result_display_diff_hunk_schema() -> Schema {
    object([
        ("oldStart", number().int()),
        ("oldLines", number().int()),
        ("newStart", number().int()),
        ("newLines", number().int()),
        ("lines", array(string())),
    ])
    .strict()
}

/// One hunk of a file diff display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultDisplayDiffHunk {
    /// The old start line.
    pub old_start: i64,
    /// The old line count.
    pub old_lines: i64,
    /// The new start line.
    pub new_start: i64,
    /// The new line count.
    pub new_lines: i64,
    /// The hunk lines.
    pub lines: Vec<String>,
}

/// `fileDiffToolResultDisplayPayloadSchema`.
pub fn file_diff_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("file_diff")),
        ("filePath", string().min(1)),
        ("additions", number().int().nonnegative()),
        ("deletions", number().int().nonnegative()),
        (
            "structuredPatch",
            array(tool_result_display_diff_hunk_schema()),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// `FileDiffToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiffToolResultDisplayPayload {
    /// The file.
    pub file_path: String,
    /// Lines added.
    pub additions: i64,
    /// Lines deleted.
    pub deletions: i64,
    /// The hunks.
    pub structured_patch: Vec<ToolResultDisplayDiffHunk>,
    /// Whether it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `success` / `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisplayOutcome {
    /// Success.
    #[serde(rename = "success")]
    Success,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
}

/// `localAgentMessageToolResultDisplayPayloadSchema`.
pub fn local_agent_message_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("local_agent_message")),
        ("status", enum_(&["success", "failed"])),
        ("error", string().optional()),
        ("message", string().optional()),
    ])
    .strict()
}

/// `LocalAgentMessageToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAgentMessageToolResultDisplayPayload {
    /// The outcome.
    pub status: DisplayOutcome,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// `taskStopToolResultDisplayPayloadSchema`.
pub fn task_stop_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("task_stop")),
        ("taskId", string().min(1)),
        ("taskType", string().min(1)),
        ("command", string().min(1).optional()),
        ("message", string().min(1)),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// `TaskStopToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStopToolResultDisplayPayload {
    /// The task.
    pub task_id: String,
    /// The task type.
    pub task_type: String,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The message.
    pub message: String,
    /// Whether it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `taskOutputToolResultDisplayPayloadSchema`.
pub fn task_output_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("task_output")),
        (
            "retrievalStatus",
            enum_(&["success", "not_ready", "timeout"]),
        ),
        (
            "taskStatus",
            string()
                .min(1)
                .max(TASK_OUTPUT_DISPLAY_MAX_STATUS_CHARS)
                .optional(),
        ),
        (
            "output",
            string()
                .min(1)
                .max(TASK_OUTPUT_DISPLAY_MAX_OUTPUT_CHARS)
                .optional(),
        ),
        ("truncated", literal(true).optional()),
    ])
    .strict()
}

/// How a task output retrieval ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskOutputDisplayRetrievalStatus {
    /// Success.
    #[serde(rename = "success")]
    Success,
    /// Not ready.
    #[serde(rename = "not_ready")]
    NotReady,
    /// Timed out.
    #[serde(rename = "timeout")]
    Timeout,
}

/// `TaskOutputToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutputToolResultDisplayPayload {
    /// How the retrieval ended.
    pub retrieval_status: TaskOutputDisplayRetrievalStatus,
    /// The task status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_status: Option<String>,
    /// The output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The output was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<True>,
}

/// `respondToCoordinatorToolResultDisplayPayloadSchema`.
pub fn respond_to_coordinator_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("respond_to_coordinator")),
        ("status", enum_(&["success", "failed"])),
    ])
    .strict()
}

/// `RespondToCoordinatorToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespondToCoordinatorToolResultDisplayPayload {
    /// The outcome.
    pub status: DisplayOutcome,
}

/// `cuaToolResultDisplayPayloadSchema`.
pub fn cua_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("cua")),
        ("schemaVersion", literal(1)),
        ("toolName", string().min(1)),
        ("status", enum_(&["success", "failed"])),
        // Old v1 records repeated ToolCallRow.input; accepted for replay only, new producers no
        // longer write it.
        ("input", string().optional()),
        ("structuredContent", string().optional()),
        ("text", string().optional()),
        ("errorCode", string().optional()),
        ("suggestedAction", string().optional()),
        ("targetApp", cua_target_app_display_schema().optional()),
        (
            "permissionStatus",
            cua_request_access_status_display_schema().optional(),
        ),
        (
            "media",
            array(
                object([
                    ("mimeType", string().min(1)),
                    // The largest base64 length of a 256 KiB raw image; the projector enforces
                    // the total budget.
                    ("data", string().min(1).max(349_528).optional()),
                    ("artifactUri", string().min(1).optional()),
                ])
                .strict(),
            )
            .max(4)
            .optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// One media item of a computer-use display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaDisplayMedia {
    /// The MIME type.
    pub mime_type: String,
    /// Base64 data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_uri: Option<String>,
}

/// `CuaToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaToolResultDisplayPayload {
    /// Always 1.
    pub schema_version: SchemaVersion1,
    /// The tool.
    pub tool_name: String,
    /// The outcome.
    pub status: DisplayOutcome,
    /// The input (old v1 records only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// Structured content as JSON text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<String>,
    /// Text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// A suggested action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_action: Option<String>,
    /// The target app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_app: Option<CuaTargetAppDisplay>,
    /// The permission state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_status: Option<CuaRequestAccessStatusDisplay>,
    /// Up to four media items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<CuaDisplayMedia>>,
    /// Whether it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `nodeReplCuaAppDisplaySchema`: the target app of a node_repl cell (computer use). `appKey`
/// is the producer's form (`darwin:<bundleId>` / `windows-aumid:<aumid>` / `windows-exe:<path>` /
/// `linux-exe:<path>`); the UI derives an icon locator from the prefix.
pub fn node_repl_cua_app_display_schema() -> Schema {
    object([
        ("appKey", string().trim().min(1).max(2_048)),
        ("displayName", string().trim().min(1).max(512).optional()),
    ])
    .strict()
}

/// `NodeReplCuaAppDisplay`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplCuaAppDisplay {
    /// The app key.
    pub app_key: String,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

fn image_mime_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            JsRegex::new(r"^image\/[a-z0-9.+-]+$", "iu")
                .expect("the image MIME pattern is a valid JavaScript regular expression")
        })
        .clone()
}

/// `nodeReplImageToolResultDisplayPayloadSchema`. `images` is optional rather than `min(1)`:
/// pure action cells of computer use (click, type) have no screenshot but still project the app.
/// The kind keeps the name node_repl_images: renaming it would strip persisted rows from the
/// strict union.
pub fn node_repl_image_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("node_repl_images")),
        (
            "images",
            array(
                object([
                    ("base64", string().min(1).max(200 * 1024)),
                    ("mimeType", string().regex(image_mime_regex())),
                ])
                .strict(),
            )
            .min(1)
            .max(2)
            .optional(),
        ),
        ("app", node_repl_cua_app_display_schema().optional()),
        ("truncated", boolean().optional()),
        ("source", literal("browser_turn_end").optional()),
    ])
    .strict()
}

/// One image of a node_repl display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplDisplayImage {
    /// Base64 data.
    pub base64: String,
    /// The MIME type.
    pub mime_type: String,
}

/// The `source` of a node_repl display: only `"browser_turn_end"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeReplDisplaySource {
    /// A browser screenshot at the end of a turn.
    #[serde(rename = "browser_turn_end")]
    BrowserTurnEnd,
}

/// `NodeReplImageToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeReplImageToolResultDisplayPayload {
    /// One or two images.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<NodeReplDisplayImage>>,
    /// The target app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<NodeReplCuaAppDisplay>,
    /// Whether it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NodeReplDisplaySource>,
}

/// `mcpToolDisplayUiPayloadSchema`: plugin UI metadata. Contracts is on zod 3 and cannot reuse
/// shared's zod 4 `mcpToolDisplayUiSchema`, so it is written again from the same constants; the
/// field sets must match (core/tests/mcp-ui-display.test.ts parses one fixture with both).
pub fn mcp_tool_display_ui_payload_schema() -> Schema {
    object([
        (
            "pluginId",
            string().min(1).max(MCP_TOOL_DISPLAY_MAX_NAME_CHARS),
        ),
        (
            "resourceUri",
            string().min(1).max(MCP_APPS_RESOURCE_URI_MAX_CHARS),
        ),
        (
            "preferredDisplayMode",
            enum_(&["inline", "fullscreen", "pip"]).optional(),
        ),
        ("prefersBorder", boolean().optional()),
        (
            "csp",
            object([
                ("connectDomains", array(string().min(1).max(512)).optional()),
                (
                    "resourceDomains",
                    array(string().min(1).max(512)).optional(),
                ),
            ])
            .strict()
            .optional(),
        ),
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
        // The raw content array JSON (at most 32 KiB) and the omitted byte count.
        (
            "content",
            string().max(MCP_APPS_CONTENT_MAX_BYTES).optional(),
        ),
        ("truncated", boolean().optional()),
        ("truncatedBytes", number().int().nonnegative().optional()),
        // An MCP isError result (the call completed but the tool reported an error).
        ("isError", literal(true).optional()),
        // Forced inline by the tool.
        ("showInline", literal(true).optional()),
        (
            "surface",
            string()
                .min(1)
                .max(MCP_APPS_SURFACE_ID_MAX_CHARS)
                .regex(MCP_APPS_SURFACE_ID_PATTERN.clone())
                .optional(),
        ),
    ])
    .strict()
}

/// How a plugin UI prefers to be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum McpPreferredDisplayMode {
    /// Inline.
    #[serde(rename = "inline")]
    Inline,
    /// Fullscreen.
    #[serde(rename = "fullscreen")]
    Fullscreen,
    /// Picture in picture.
    #[serde(rename = "pip")]
    Pip,
}

/// The CSP relaxations of a plugin UI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDisplayCsp {
    /// Allowed connect domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_domains: Option<Vec<String>>,
    /// Allowed resource domains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_domains: Option<Vec<String>>,
}

/// Plugin UI metadata of an MCP tool display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDisplayUiPayload {
    /// The plugin.
    pub plugin_id: String,
    /// The UI resource.
    pub resource_uri: String,
    /// The preferred display mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_display_mode: Option<McpPreferredDisplayMode>,
    /// Whether it prefers a border.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefers_border: Option<bool>,
    /// CSP relaxations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csp: Option<McpToolDisplayCsp>,
    /// Structured content as JSON text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<String>,
    /// Widget metadata as JSON text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget_meta: Option<String>,
    /// The raw content array as JSON text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Omitted bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_bytes: Option<i64>,
    /// An MCP isError result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<True>,
    /// Forced inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_inline: Option<True>,
    /// The surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
}

/// `mcpToolResultDisplayPayloadSchema`.
pub fn mcp_tool_result_display_payload_schema() -> Schema {
    let codes: Vec<&str> = OFFICIAL_MCP_TOOL_ERROR_CODES
        .iter()
        .map(|code| code.as_str())
        .collect();
    object([
        ("kind", literal("mcp_tool")),
        (
            "serverName",
            string().min(1).max(MCP_TOOL_DISPLAY_MAX_NAME_CHARS),
        ),
        (
            "toolName",
            string().min(1).max(MCP_TOOL_DISPLAY_MAX_NAME_CHARS),
        ),
        (
            "description",
            string()
                .min(1)
                .max(MCP_TOOL_DISPLAY_MAX_DESCRIPTION_CHARS)
                .optional(),
        ),
        // The structured marker an official MCP server sends when the call is unavailable
        // (quota exhausted / no Coding Plan); only on isError results of official MCPs.
        (
            "unavailable",
            object([("code", enum_(&codes))]).strict().optional(),
        ),
        // In step with shared's v4 toolDisplay mcp_tool.ui; both strict.
        ("ui", mcp_tool_display_ui_payload_schema().optional()),
    ])
    .strict()
}

/// The unavailability marker of an official MCP tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolUnavailable {
    /// The code.
    pub code: OfficialMcpToolErrorCode,
}

/// `McpToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolResultDisplayPayload {
    /// The MCP server.
    pub server_name: String,
    /// The tool.
    pub tool_name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The unavailability marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<McpToolUnavailable>,
    /// Plugin UI metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<McpToolDisplayUiPayload>,
}

/// `createWorkflowToolResultDisplayPayloadSchema`. The field set is **frozen**: an extra key on
/// an existing kind does not mean "an old client reads one field less" but "the whole display
/// fails validation" at two strict parse points, taking the whole tool result with it.
/// Gate-specific facts travel in the tool input instead.
pub fn create_workflow_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("create_workflow")),
        ("ok", boolean()),
        ("errorCount", number().int().nonnegative()),
        (
            "diagnostics",
            array(create_workflow_tool_result_display_diagnostic_schema())
                .max(CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS),
        ),
        // Bounded at the tool output edge already; the display reuses the contract.
        (
            "causalityGraph",
            create_workflow_causality_graph_schema().optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// `CreateWorkflowToolResultDisplayPayload` (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowToolResultDisplayPayload {
    /// Whether the script typechecked.
    pub ok: bool,
    /// Errors.
    pub error_count: i64,
    /// Diagnostics.
    pub diagnostics: Vec<CreateWorkflowToolResultDisplayDiagnostic>,
    /// The causality graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causality_graph: Option<CreateWorkflowCausalityGraph>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// Contracts is on zod 3 and the app on zod 4; the same strict contract as
/// shared/bash-output-display.ts.
fn bash_output_display_schema() -> Schema {
    object([
        ("kind", literal("bash_output")),
        ("output", string().max(150_000)),
        ("truncated", boolean()),
        ("outputPath", string().min(1).max(32_768).optional()),
    ])
    .strict()
}

/// The bash output display (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BashOutputDisplayPayload {
    /// The output.
    pub output: String,
    /// Whether it was truncated.
    pub truncated: bool,
    /// The full output file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
}

/// `toolResultDisplayPayloadSchema`.
pub fn tool_result_display_payload_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            bash_output_display_schema(),
            file_diff_tool_result_display_payload_schema(),
            local_agent_message_tool_result_display_payload_schema(),
            task_stop_tool_result_display_payload_schema(),
            task_output_tool_result_display_payload_schema(),
            respond_to_coordinator_tool_result_display_payload_schema(),
            cua_tool_result_display_payload_schema(),
            node_repl_image_tool_result_display_payload_schema(),
            mcp_tool_result_display_payload_schema(),
            create_workflow_tool_result_display_payload_schema(),
            get_workflow_run_tool_result_display_payload_schema(),
            list_workflow_runs_tool_result_display_payload_schema(),
            eval_workflow_snippet_tool_result_display_payload_schema(),
            saved_workflow_list_tool_result_display_payload_schema(),
            list_models_tool_result_display_payload_schema(),
            resume_workflow_run_tool_result_display_payload_schema(),
        ],
    )
}

/// The display payload of a tool result (`ToolResultDisplayPayload`), tagged by `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ToolResultDisplayPayload {
    /// `bash_output`.
    #[serde(rename = "bash_output")]
    BashOutput(BashOutputDisplayPayload),
    /// `file_diff`.
    #[serde(rename = "file_diff")]
    FileDiff(FileDiffToolResultDisplayPayload),
    /// `local_agent_message`.
    #[serde(rename = "local_agent_message")]
    LocalAgentMessage(LocalAgentMessageToolResultDisplayPayload),
    /// `task_stop`.
    #[serde(rename = "task_stop")]
    TaskStop(TaskStopToolResultDisplayPayload),
    /// `task_output`.
    #[serde(rename = "task_output")]
    TaskOutput(TaskOutputToolResultDisplayPayload),
    /// `respond_to_coordinator`.
    #[serde(rename = "respond_to_coordinator")]
    RespondToCoordinator(RespondToCoordinatorToolResultDisplayPayload),
    /// `cua`.
    #[serde(rename = "cua")]
    Cua(Box<CuaToolResultDisplayPayload>),
    /// `node_repl_images`.
    #[serde(rename = "node_repl_images")]
    NodeReplImages(NodeReplImageToolResultDisplayPayload),
    /// `mcp_tool`.
    #[serde(rename = "mcp_tool")]
    McpTool(Box<McpToolResultDisplayPayload>),
    /// `create_workflow`.
    #[serde(rename = "create_workflow")]
    CreateWorkflow(CreateWorkflowToolResultDisplayPayload),
    /// `get_workflow_run`.
    #[serde(rename = "get_workflow_run")]
    GetWorkflowRun(Box<GetWorkflowRunToolResultDisplayPayload>),
    /// `list_workflow_runs`.
    #[serde(rename = "list_workflow_runs")]
    ListWorkflowRuns(ListWorkflowRunsToolResultDisplayPayload),
    /// `eval_workflow_snippet`.
    #[serde(rename = "eval_workflow_snippet")]
    EvalWorkflowSnippet(EvalWorkflowSnippetToolResultDisplayPayload),
    /// `saved_workflow_list`.
    #[serde(rename = "saved_workflow_list")]
    SavedWorkflowList(SavedWorkflowListToolResultDisplayPayload),
    /// `list_models`.
    #[serde(rename = "list_models")]
    ListModels(ListModelsToolResultDisplayPayload),
    /// `resume_workflow_run`.
    #[serde(rename = "resume_workflow_run")]
    ResumeWorkflowRun(ResumeWorkflowRunToolResultDisplayPayload),
}

/// `toolResultSerializationMetadataSchema`.
pub fn tool_result_serialization_metadata_schema() -> Schema {
    object([
        ("truncated", boolean()),
        ("originalBytes", number().int().nonnegative()),
        ("returnedBytes", number().int().nonnegative()),
        ("budgetStrategy", enum_(&["inline", "truncate", "artifact"])),
        ("artifactPath", string().min(1).optional()),
    ])
    .strict()
}

/// How a tool result was serialized (`ToolResultSerializationMetadata`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultSerializationMetadata {
    /// Whether it was truncated.
    pub truncated: bool,
    /// The original size.
    pub original_bytes: i64,
    /// The returned size.
    pub returned_bytes: i64,
    /// The budget strategy.
    pub budget_strategy: ToolResultBudgetStrategy,
    /// The artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
}

/// `completedToolPartMetadataSchema` (passthrough: other keys are kept). An error result keeps
/// its string content; accepting only arrays would make V4 cold recovery drop the whole
/// metadata, display included.
pub fn completed_tool_part_metadata_schema() -> Schema {
    object([
        (
            "modelContent",
            union(vec![string(), persisted_tool_search_content_schema()]).optional(),
        ),
        (
            "schemaVersion",
            literal(COMPLETED_TOOL_PART_METADATA_SCHEMA_VERSION),
        ),
        ("display", tool_result_display_payload_schema().optional()),
        (
            "serialization",
            tool_result_serialization_metadata_schema().optional(),
        ),
    ])
    .passthrough()
}

/// The model-visible content of a completed tool part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CompletedToolModelContent {
    /// Text (error results).
    Text(String),
    /// Tool search content blocks.
    Blocks(Vec<PersistedToolSearchContentItem>),
}

/// The metadata of a completed tool part (`CompletedToolPartMetadata`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedToolPartMetadata {
    /// The model-visible content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_content: Option<CompletedToolModelContent>,
    /// Always 1.
    pub schema_version: SchemaVersion1,
    /// The display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// The serialization facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serialization: Option<ToolResultSerializationMetadata>,
    /// Every other key (passthrough).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Parses persisted tool part metadata after scrubbing its display
/// (`parseCompletedToolPartMetadata`); `None` when it does not validate.
pub fn parse_completed_tool_part_metadata(input: &Value) -> Option<CompletedToolPartMetadata> {
    let scrubbed = match input {
        Value::Object(map) if map.contains_key("display") => {
            let mut map = map.clone();
            if let Some(display) = map.get_mut("display") {
                *display = scrub_persisted_display(display.clone());
            }
            Value::Object(map)
        }
        other => other.clone(),
    };
    let data = zc_schema::zod3::parse(&completed_tool_part_metadata_schema(), &scrubbed).ok()?;
    serde_json::from_value(data).ok()
}

/// Parses a display payload after scrubbing it (`parseToolResultDisplayPayload`); `None` when it
/// does not validate.
pub fn parse_tool_result_display_payload(input: &Value) -> Option<ToolResultDisplayPayload> {
    let scrubbed = scrub_persisted_display(input.clone());
    let data = zc_schema::zod3::parse(&tool_result_display_payload_schema(), &scrubbed).ok()?;
    serde_json::from_value(data).ok()
}

/// The common cleaning before parsing. A display is **persisted** (`metadata.display` of the tool
/// part) and strictly re-parsed on every read, and the renderer has a strict mirror schema per
/// frame, so stripping must happen on the CLI side before parsing; the two entry points above are
/// the only gate. Each stripper knows one kind and changes only keys that are present.
fn scrub_persisted_display(display: Value) -> Value {
    strip_provider_stop_from_get_workflow_run_error(strip_withdrawn_refined_names(display))
}

/// Strips `providerStop` from persisted get_workflow_run cards: early builders wrote the
/// model-only `providerStop` into the display, and the renderer mirror only ever accepted
/// `{code, message}`. Only for kind get_workflow_run with a plain-object error that has the key.
fn strip_provider_stop_from_get_workflow_run_error(mut display: Value) -> Value {
    let Value::Object(map) = &mut display else {
        return display;
    };
    if map.get("kind").and_then(Value::as_str) != Some("get_workflow_run") {
        return display;
    }
    if let Some(Value::Object(error)) = map.get_mut("error")
        && error.contains_key("providerStop")
    {
        error.shift_remove("providerStop");
    }
    display
}

/// Strips withdrawn model-refined names: older persisted create_workflow displays may carry
/// `refinedName` on lanes and phases and `refinedLabel` on steps; both entry points are strict, so
/// without stripping a whole old display (graph included) would be rejected. Only for kind
/// create_workflow with a causalityGraph object; never adds absent keys.
fn strip_withdrawn_refined_names(mut display: Value) -> Value {
    let Value::Object(map) = &mut display else {
        return display;
    };
    if map.get("kind").and_then(Value::as_str) != Some("create_workflow") {
        return display;
    }
    if let Some(Value::Object(graph)) = map.get_mut("causalityGraph") {
        for (list, key) in [
            ("lanes", "refinedName"),
            ("steps", "refinedLabel"),
            ("phases", "refinedName"),
        ] {
            if let Some(items) = graph.get_mut(list) {
                without_key(items, key);
            }
        }
    }
    display
}

fn without_key(items: &mut Value, key: &str) {
    let Value::Array(items) = items else {
        return;
    };
    for item in items {
        if let Value::Object(item) = item {
            item.shift_remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn display_payloads_round_trip_with_kind_first() {
        let cases = [
            r#"{"kind":"bash_output","output":"ok","truncated":false}"#,
            r#"{"kind":"file_diff","filePath":"a.rs","additions":1,"deletions":0,"structuredPatch":[{"oldStart":1,"oldLines":0,"newStart":1,"newLines":1,"lines":["+x"]}]}"#,
            r#"{"kind":"task_output","retrievalStatus":"success","output":"done","truncated":true}"#,
            r#"{"kind":"resume_workflow_run","runId":"r1"}"#,
            r#"{"kind":"mcp_tool","serverName":"s","toolName":"t","unavailable":{"code":"quota_exceeded"}}"#,
        ];
        for text in cases {
            let value: Value = serde_json::from_str(text).unwrap();
            let payload = parse_tool_result_display_payload(&value).expect(text);
            assert_eq!(serde_json::to_string(&payload).unwrap(), text);
        }
    }

    #[test]
    fn scrubbing_strips_withdrawn_and_model_only_keys() {
        let display = json!({
            "kind": "create_workflow",
            "ok": true,
            "errorCount": 0,
            "diagnostics": [],
            "causalityGraph": {
                "steps": [{"id": "ask#1", "kind": "ask", "label": "L", "lane": "a", "refinedLabel": "x"}],
                "lanes": [{"id": "a", "refinedName": "y"}],
                "participants": [],
                "handoffs": []
            }
        });
        assert!(parse_tool_result_display_payload(&display).is_some());
        let run_card = json!({
            "kind": "get_workflow_run", "runId": "r", "label": "l", "status": "errored",
            "usage": {"spentTokens": 0, "nodesObserved": 0, "nodesRunning": 0, "nodesCompleted": 0, "nodesFailed": 0},
            "actors": [], "logTail": [],
            "error": {"code": "ProviderStop", "message": "m", "providerStop": {"kind": "quota", "reason": "r"}}
        });
        let parsed = parse_tool_result_display_payload(&run_card).expect("scrubbed card parses");
        let ToolResultDisplayPayload::GetWorkflowRun(card) = parsed else {
            panic!("wrong kind");
        };
        assert_eq!(card.error.unwrap().code, "ProviderStop");
    }

    #[test]
    fn completed_metadata_keeps_unknown_keys_and_string_content() {
        let value = json!({
            "modelContent": "error text",
            "schemaVersion": 1,
            "display": {"kind": "bash_output", "output": "", "truncated": true},
            "custom": {"a": 1}
        });
        let metadata = parse_completed_tool_part_metadata(&value).unwrap();
        assert_eq!(
            metadata.model_content,
            Some(CompletedToolModelContent::Text("error text".to_string()))
        );
        assert_eq!(metadata.extra.get("custom"), Some(&json!({"a": 1})));
        assert!(parse_completed_tool_part_metadata(&json!({"schemaVersion": 2})).is_none());
    }

    #[test]
    fn node_repl_mime_type_is_checked_case_insensitively() {
        let schema = node_repl_image_tool_result_display_payload_schema();
        let ok = json!({"kind": "node_repl_images", "images": [{"base64": "AA", "mimeType": "IMAGE/PNG"}]});
        assert!(zc_schema::zod3::parse(&schema, &ok).is_ok());
        let bad = json!({"kind": "node_repl_images", "images": [{"base64": "AA", "mimeType": "text/plain"}]});
        assert!(zc_schema::zod3::parse(&schema, &bad).is_err());
    }
}
