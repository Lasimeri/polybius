//! Port of `packages/shared/src/zcode-protocol-v4/toolDisplay.ts`: the display layer schemas of
//! the zcode-protocol-v4 toolCall. Split out of rows (both sides growing pushed rows over the
//! oxlint max-lines of 400). This file holds only the pure display unions that do not depend on
//! rowBaseFields; rows depends on it one way, without cycles.
//!
//! Differences from the TypeScript:
//! - Every member of the two display unions carries its literal `kind` as a one-variant enum
//!   field (members imported from other files already do), so the unions are
//!   `#[serde(untagged)]` enums: the literal fields tell the members apart.
//! - `display: ....optional().catch(undefined)` is `.catch_(null)`: a `zc_schema` catch value is
//!   always a JSON value. The parsed object holds `null` where zod holds `undefined`; both
//!   deserialize to `None`.
//! - `cuaRequestAccessStatusSchema` (cua_permission) and `mcpToolDisplayUiSchema`
//!   (mcp_apps::schemas) come from files of another lane, coded against the names
//!   docs/PORTING.md section 3 predicts.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, string,
};

use super::super::bash_output_display::{BashOutputDisplay, bash_output_display_schema};
use super::super::mcp_apps::schemas::{McpToolDisplayUi, mcp_tool_display_ui_schema};
use super::super::official_mcp_tool_error::{
    OFFICIAL_MCP_TOOL_ERROR_CODES, OfficialMcpToolErrorCode,
};
use super::core::{Timestamp, timestamp_schema};
use super::create_workflow_display::{
    ToolCallCreateWorkflowDisplay, tool_call_create_workflow_display_schema,
};
use super::cua_permission::{CuaRequestAccessStatus, cua_request_access_status_schema};
use super::workflow_observation_display::{
    ToolCallEvalWorkflowSnippetDisplay, ToolCallGetWorkflowRunDisplay, ToolCallListModelsDisplay,
    ToolCallListWorkflowRunsDisplay, ToolCallResumeWorkflowRunDisplay,
    ToolCallSavedWorkflowListDisplay, tool_call_eval_workflow_snippet_display_schema,
    tool_call_get_workflow_run_display_schema, tool_call_list_models_display_schema,
    tool_call_list_workflow_runs_display_schema, tool_call_resume_workflow_run_display_schema,
    tool_call_saved_workflow_list_display_schema,
};

macro_rules! literal_kind {
    ($name:ident, $variant:ident, $value:literal) => {
        #[doc = concat!("The literal `kind: \"", $value, "\"`.")]
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            #[doc = concat!("`\"", $value, "\"`")]
            #[default]
            #[serde(rename = $value)]
            $variant,
        }
    };
}

literal_kind!(FileDiffDisplayKind, FileDiff, "file_diff");
literal_kind!(
    LocalAgentMessageDisplayKind,
    LocalAgentMessage,
    "local_agent_message"
);
literal_kind!(TaskStopDisplayKind, TaskStop, "task_stop");
literal_kind!(TaskOutputDisplayKind, TaskOutput, "task_output");
literal_kind!(
    RespondToCoordinatorDisplayKind,
    RespondToCoordinator,
    "respond_to_coordinator"
);
literal_kind!(CuaDisplayKind, Cua, "cua");
literal_kind!(McpToolDisplayKind, McpTool, "mcp_tool");
literal_kind!(
    NodeReplImagesDisplayKind,
    NodeReplImages,
    "node_repl_images"
);

fn mcp_unavailable_schema() -> Schema {
    let codes: Vec<&str> = OFFICIAL_MCP_TOOL_ERROR_CODES
        .iter()
        .map(|code| code.as_str())
        .collect();
    object([("code", enum_(&codes))]).strict()
}

fn mcp_tool_display_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("kind", literal("mcp_tool")),
        ("serverName", string().min(1).max(256)),
        ("toolName", string().min(1).max(256)),
        ("description", string().min(1).max(4 * 1024).optional()),
        // The same source as toolCallMcpDisplaySchema: without the declaration here, zod would
        // silently strip the unavailable the agent sends, and the official MCP quota hint would
        // break on the v4 path (the same display strip trap as at the top of this file).
        ("unavailable", mcp_unavailable_schema().optional()),
        // Plugin UI metadata; reused from the same source as mcpToolResultDisplayPayloadSchema
        // of the CLI contracts, see mcp-apps/schemas.
        ("ui", mcp_tool_display_ui_schema().optional()),
    ]
}

fn task_output_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("kind", literal("task_output")),
        (
            "retrievalStatus",
            enum_(&["success", "not_ready", "timeout"]),
        ),
        ("taskStatus", string().min(1).max(64).optional()),
        ("output", string().min(1).max(2_000).optional()),
        ("truncated", literal(true).optional()),
    ]
}

fn respond_to_coordinator_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("kind", literal("respond_to_coordinator")),
        ("status", enum_(&["success", "failed"])),
    ]
}

// The structured display model of a toolCall's final output (ported from feat; CUA tools carry
// errorCode, suggestedAction, media (screenshots) and other structured content to the renderer
// through the kind:"cua" branch). Before consume-main this union and the toolOutputSchema.display
// field were missing: protocol zod validation stripped the whole display the agent sent, the UI
// never got display?.kind==="cua", and CUA tool calls degraded to the fallback rendering.
/// The display of a tool result.
pub fn tool_result_display_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            bash_output_display_schema(),
            object([
                ("kind", literal("file_diff")),
                ("filePath", string().min(1)),
                ("additions", number().int().nonnegative()),
                ("deletions", number().int().nonnegative()),
                (
                    "structuredPatch",
                    array(object([
                        ("oldStart", number().int()),
                        ("oldLines", number().int()),
                        ("newStart", number().int()),
                        ("newLines", number().int()),
                        ("lines", array(string())),
                    ])),
                ),
                ("truncated", boolean().optional()),
            ]),
            object([
                ("kind", literal("local_agent_message")),
                ("status", enum_(&["success", "failed"])),
                ("error", string().optional()),
                ("message", string().optional()),
            ]),
            object([
                ("kind", literal("task_stop")),
                ("taskId", string().min(1)),
                ("taskType", string().min(1)),
                ("command", string().min(1).optional()),
                ("message", string().min(1)),
                ("truncated", boolean().optional()),
            ]),
            object(task_output_fields()),
            object(respond_to_coordinator_fields()),
            object([
                ("kind", literal("cua")),
                ("schemaVersion", literal(1)),
                ("toolName", string().min(1)),
                ("status", enum_(&["success", "failed"])),
                // Old v1 snapshots repeated ToolCallRow.input; still accepted for history replay.
                ("input", string().optional()),
                ("structuredContent", string().optional()),
                ("text", string().optional()),
                ("errorCode", string().optional()),
                ("suggestedAction", string().optional()),
                (
                    "permissionStatus",
                    cua_request_access_status_schema().optional(),
                ),
                (
                    "targetApp",
                    object([
                        ("schemaVersion", literal(1)),
                        ("displayName", string().trim().min(1).max(512).optional()),
                        (
                            "iconLocators",
                            array(discriminated_union(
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
                            ))
                            .max(3),
                        ),
                    ])
                    .strict()
                    .optional(),
                ),
                (
                    "media",
                    array(object([
                        ("mimeType", string().min(1)),
                        ("data", string().min(1).max(349_528).optional()),
                        ("artifactUri", string().min(1).optional()),
                    ]))
                    .max(4)
                    .optional(),
                ),
                ("truncated", boolean().optional()),
            ]),
            object(mcp_tool_display_fields()),
            // buildToolOutput puts the CLI-side ToolResultDisplayPayload into toolOutput.display
            // as is, and this union is strict: without create_workflow as a member, the
            // CreateWorkflow display would be rejected or stripped whole and the tool card would
            // degrade to plain text. The member lists of both sides must stay in sync (the same as
            // toolResultDisplayPayloadSchema of the contracts), so the toolCall-side schema of the
            // same shape is reused directly.
            tool_call_create_workflow_display_schema(),
            // The five display kinds of the observing workflow tools plus the resume card of
            // ResumeWorkflowRun (as above: in sync with the contracts, a missing member = the
            // whole block stripped).
            tool_call_get_workflow_run_display_schema(),
            tool_call_list_workflow_runs_display_schema(),
            tool_call_eval_workflow_snippet_display_schema(),
            tool_call_saved_workflow_list_display_schema(),
            tool_call_list_models_display_schema(),
            tool_call_resume_workflow_run_display_schema(),
        ],
    )
}

/// One hunk of a structured patch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiffHunk {
    /// The first old line.
    pub old_start: i64,
    /// The old line count.
    pub old_lines: i64,
    /// The first new line.
    pub new_start: i64,
    /// The new line count.
    pub new_lines: i64,
    /// The hunk lines.
    pub lines: Vec<String>,
}

/// The `file_diff` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiffDisplay {
    /// Always `"file_diff"`.
    pub kind: FileDiffDisplayKind,
    /// The file.
    pub file_path: String,
    /// Lines added.
    pub additions: u64,
    /// Lines removed.
    pub deletions: u64,
    /// The hunks.
    pub structured_patch: Vec<FileDiffHunk>,
    /// Whether the patch was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// Success or failure of a display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolDisplayStatus {
    /// `"success"`
    Success,
    /// `"failed"`
    Failed,
}

/// The `local_agent_message` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAgentMessageDisplay {
    /// Always `"local_agent_message"`.
    pub kind: LocalAgentMessageDisplayKind,
    /// The status.
    pub status: ToolDisplayStatus,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The `task_stop` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStopDisplay {
    /// Always `"task_stop"`.
    pub kind: TaskStopDisplayKind,
    /// The task.
    pub task_id: String,
    /// The task type.
    pub task_type: String,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The message.
    pub message: String,
    /// Whether it was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// How a task output retrieval went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskOutputRetrievalStatus {
    /// `"success"`
    Success,
    /// `"not_ready"`
    NotReady,
    /// `"timeout"`
    Timeout,
}

/// The `task_output` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutputDisplay {
    /// Always `"task_output"`.
    pub kind: TaskOutputDisplayKind,
    /// How the retrieval went.
    pub retrieval_status: TaskOutputRetrievalStatus,
    /// The task status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_status: Option<String>,
    /// The output head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// `true` when the output was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The `respond_to_coordinator` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RespondToCoordinatorDisplay {
    /// Always `"respond_to_coordinator"`.
    pub kind: RespondToCoordinatorDisplayKind,
    /// The status.
    pub status: ToolDisplayStatus,
}

/// A locator of the target app icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum CuaIconLocator {
    /// `kind: "darwin-bundle-id"`
    #[serde(rename = "darwin-bundle-id")]
    DarwinBundleId {
        /// The bundle id.
        value: String,
    },
    /// `kind: "windows-executable-path"`
    #[serde(rename = "windows-executable-path")]
    WindowsExecutablePath {
        /// The executable path.
        value: String,
    },
    /// `kind: "windows-aumid"`
    #[serde(rename = "windows-aumid")]
    WindowsAumid {
        /// The application user model id.
        value: String,
    },
}

/// The target app of a CUA call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaTargetApp {
    /// Always 1.
    pub schema_version: i64,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The icon locators (at most three).
    pub icon_locators: Vec<CuaIconLocator>,
}

/// One media item of a CUA display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaMedia {
    /// The media type.
    pub mime_type: String,
    /// The inline data (base64).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The artifact URI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_uri: Option<String>,
}

/// The `cua` display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaDisplay {
    /// Always `"cua"`.
    pub kind: CuaDisplayKind,
    /// Always 1.
    pub schema_version: i64,
    /// The tool.
    pub tool_name: String,
    /// The status.
    pub status: ToolDisplayStatus,
    /// The input (old snapshots only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// The structured content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<String>,
    /// The text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// The suggested action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_action: Option<String>,
    /// The permission status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_status: Option<CuaRequestAccessStatus>,
    /// The target app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_app: Option<CuaTargetApp>,
    /// The media (at most four).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<CuaMedia>>,
    /// Whether the display was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// Why an official MCP tool call is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolUnavailable {
    /// The code.
    pub code: OfficialMcpToolErrorCode,
}

/// The `mcp_tool` display (also the type of `toolCallMcpDisplaySchema`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDisplay {
    /// Always `"mcp_tool"`.
    pub kind: McpToolDisplayKind,
    /// The MCP server.
    pub server_name: String,
    /// The tool.
    pub tool_name: String,
    /// The tool description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Why the official MCP call is unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<McpToolUnavailable>,
    /// The plugin UI metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<McpToolDisplayUi>,
}

/// The type inferred from [`tool_result_display_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolResultDisplay {
    /// `kind: "bash_output"`
    BashOutput(BashOutputDisplay),
    /// `kind: "file_diff"`
    FileDiff(FileDiffDisplay),
    /// `kind: "local_agent_message"`
    LocalAgentMessage(LocalAgentMessageDisplay),
    /// `kind: "task_stop"`
    TaskStop(TaskStopDisplay),
    /// `kind: "task_output"`
    TaskOutput(TaskOutputDisplay),
    /// `kind: "respond_to_coordinator"`
    RespondToCoordinator(RespondToCoordinatorDisplay),
    /// `kind: "cua"`
    Cua(CuaDisplay),
    /// `kind: "mcp_tool"`
    McpTool(McpToolDisplay),
    /// `kind: "create_workflow"`
    CreateWorkflow(ToolCallCreateWorkflowDisplay),
    /// `kind: "get_workflow_run"`
    GetWorkflowRun(ToolCallGetWorkflowRunDisplay),
    /// `kind: "list_workflow_runs"`
    ListWorkflowRuns(ToolCallListWorkflowRunsDisplay),
    /// `kind: "eval_workflow_snippet"`
    EvalWorkflowSnippet(ToolCallEvalWorkflowSnippetDisplay),
    /// `kind: "saved_workflow_list"`
    SavedWorkflowList(ToolCallSavedWorkflowListDisplay),
    /// `kind: "list_models"`
    ListModels(ToolCallListModelsDisplay),
    /// `kind: "resume_workflow_run"`
    ResumeWorkflowRun(ToolCallResumeWorkflowRunDisplay),
}

// Section 4.4.5 toolCall. The final output of every tier is cut head plus tail (R-10); beyond
// that truncated.ref pulls on demand.
//
// display has **no gate** at the envelope level (`.optional().catch(undefined)`): a failed parse
// degrades to "this card has no payload" instead of failing the whole row, frame or
// subscription. The four embedding points share this rule: toolOutputSchema here, toolCallRow of
// rows, the confirmation preview of snapshot, the launch row graph of workflow-row-meta; spec in
// docs/v4-refactor/10-protocol-spec.md section 4.4.5 and closed rule 11 of
// docs/v4-refactor/04-sync-and-recovery.md.
//
// Root cause (2026-09-21, sess_4142de31): display is a decorative payload but grew inside the
// liveness-critical envelope. The CLI added two lineage keys to the run rows of
// `list_workflow_runs`, this side's mirror lagged, the whole frame was rejected with
// `proto.frameAssemblyInvalidPayload`, the recovery ladder retried the same content, and the
// session stopped at `fault.subscription.recoveryFailed`; every snapshot replayed the same stored
// payload, so the session never healed. The same incident happened on 2026-09-17
// (`providerStop` of `get_workflow_run`), and only that one field was fixed then.
//
// Strictness is not lost, it moved back to its layer: the renderer's readToolResultDisplay
// (packages/ui/src/ToolCallBlocks/toolResultDisplay.ts) already parses strictly per kind, and a
// failure returns undefined and degrades the card to plain text, the behaviour every spec has
// promised. The envelope gate was a duplicate second gate whose only unique effect was killing
// the session.
//
// Member schemas stay `.strict()`: they define "the shapes this side knows", and catch only
// demotes "unknown" from fatal to no card. The price is that skew becomes silent; it is
// compensated by parity tests between builder and mirror, not by live subscriptions finding it.
/// The output of a tool call.
pub fn tool_output_schema() -> Schema {
    object([
        ("text", string()),
        (
            "display",
            tool_result_display_schema().optional().catch_(Value::Null),
        ),
        (
            "truncated",
            object([("totalBytes", number()), ("ref", string())]).optional(),
        ),
    ])
}

/// The truncation of a tool output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolOutputTruncated {
    /// The total bytes.
    pub total_bytes: f64,
    /// The reference to pull the full output.
    #[serde(rename = "ref")]
    pub ref_: String,
}

/// The type inferred from [`tool_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolOutput {
    /// The text.
    pub text: String,
    /// The display (absent when it failed to parse).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplay>,
    /// The truncation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<ToolOutputTruncated>,
}

// The progress of a running tool: MCP `notifications/progress` projected onto the row through
// the ToolCallProgress event. fraction derives from the payload's progress/total (absent without
// total); bytes and previewLine are kept for shell-output progress.
/// The progress of a running tool.
pub fn tool_progress_schema() -> Schema {
    object([
        ("bytes", number().optional()),
        ("previewLine", string().optional()),
        ("fraction", number().min(0).max(1).optional()),
        ("total", number().optional()),
        ("message", string().max(200).optional()),
        ("updatedAt", timestamp_schema()),
    ])
}

/// The type inferred from [`tool_progress_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgress {
    /// Output bytes so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<f64>,
    /// The latest output line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_line: Option<String>,
    /// The progress in [0, 1].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
    /// The total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When it was updated.
    pub updated_at: Timestamp,
}

/// The target app identity of a node_repl cell (the tool card icon of Computer Use). Must be the
/// same set as `nodeReplCuaAppDisplaySchema` of the CLI contracts: both sides are strict, and one
/// missing field strips the whole display.
fn tool_call_node_repl_cua_app_display_schema() -> Schema {
    object([
        ("appKey", string().trim().min(1).max(2_048)),
        ("displayName", string().trim().min(1).max(512).optional()),
    ])
    .strict()
}

fn image_mime_type_regex() -> JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            JsRegex::new(r"^image\/[a-z0-9.+-]+$", "iu").expect("the image type pattern is valid")
        })
        .clone()
}

fn tool_call_node_repl_image_display_schema() -> Schema {
    object([
        ("kind", literal("node_repl_images")),
        // images is optional: a pure action cell of CUA has no screenshot but still carries the
        // app identity. The kind name stays: renaming it would fail persisted rows whole in this
        // strict union.
        (
            "images",
            array(
                object([
                    ("base64", string().min(1).max(200 * 1024)),
                    ("mimeType", string().regex(image_mime_type_regex())),
                ])
                .strict(),
            )
            .min(1)
            .max(2)
            .optional(),
        ),
        (
            "app",
            tool_call_node_repl_cua_app_display_schema().optional(),
        ),
        ("truncated", boolean().optional()),
        ("source", literal("browser_turn_end").optional()),
    ])
    .strict()
}

fn tool_call_task_output_display_schema() -> Schema {
    object(task_output_fields()).strict()
}

fn tool_call_respond_to_coordinator_display_schema() -> Schema {
    object(respond_to_coordinator_fields()).strict()
}

/// The structured marker the official server MCP sends when it judges this call unavailable
/// (quota used up, no coding plan) is the `unavailable` field. The CLI fills it only for official
/// sources with isError, and the UI shows a hint above the input box by it. Must stay in sync
/// with mcpToolResultDisplayPayloadSchema of the CLI contracts: both are strict, and one missing
/// side fails the whole row.
fn tool_call_mcp_display_schema() -> Schema {
    object(mcp_tool_display_fields()).strict()
}

/// The app identity of a node_repl cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplCuaAppDisplay {
    /// The app key.
    pub app_key: String,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// One image of a node_repl cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeReplImage {
    /// The image bytes in base64.
    pub base64: String,
    /// The image media type.
    pub mime_type: String,
}

/// The literal `source: "browser_turn_end"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeReplImagesSource {
    /// `"browser_turn_end"`
    #[default]
    #[serde(rename = "browser_turn_end")]
    BrowserTurnEnd,
}

/// The `node_repl_images` display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeReplImagesDisplay {
    /// Always `"node_repl_images"`.
    pub kind: NodeReplImagesDisplayKind,
    /// The images (one or two).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<NodeReplImage>>,
    /// The target app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<NodeReplCuaAppDisplay>,
    /// Whether the images were cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// `"browser_turn_end"` for the screenshot at the end of a browser turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NodeReplImagesSource>,
}

/// The display of a tool call row.
pub fn tool_call_display_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            tool_call_node_repl_image_display_schema(),
            tool_call_task_output_display_schema(),
            tool_call_respond_to_coordinator_display_schema(),
            tool_call_mcp_display_schema(),
            tool_call_create_workflow_display_schema(),
            tool_call_get_workflow_run_display_schema(),
            tool_call_list_workflow_runs_display_schema(),
            tool_call_eval_workflow_snippet_display_schema(),
            tool_call_saved_workflow_list_display_schema(),
            tool_call_list_models_display_schema(),
            tool_call_resume_workflow_run_display_schema(),
        ],
    )
}

/// The type inferred from [`tool_call_display_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolCallDisplay {
    /// `kind: "node_repl_images"`
    NodeReplImages(NodeReplImagesDisplay),
    /// `kind: "task_output"`
    TaskOutput(TaskOutputDisplay),
    /// `kind: "respond_to_coordinator"`
    RespondToCoordinator(RespondToCoordinatorDisplay),
    /// `kind: "mcp_tool"`
    McpTool(McpToolDisplay),
    /// `kind: "create_workflow"`
    CreateWorkflow(ToolCallCreateWorkflowDisplay),
    /// `kind: "get_workflow_run"`
    GetWorkflowRun(ToolCallGetWorkflowRunDisplay),
    /// `kind: "list_workflow_runs"`
    ListWorkflowRuns(ToolCallListWorkflowRunsDisplay),
    /// `kind: "eval_workflow_snippet"`
    EvalWorkflowSnippet(ToolCallEvalWorkflowSnippetDisplay),
    /// `kind: "saved_workflow_list"`
    SavedWorkflowList(ToolCallSavedWorkflowListDisplay),
    /// `kind: "list_models"`
    ListModels(ToolCallListModelsDisplay),
    /// `kind: "resume_workflow_run"`
    ResumeWorkflowRun(ToolCallResumeWorkflowRunDisplay),
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tool_output_display_is_not_a_gate() {
        let output =
            json!({"text": "t", "display": {"kind": "list_workflow_runs", "runs": [{"x": 1}]}});
        let parsed = tool_output_schema()
            .parse(&output)
            .expect("display failure is not fatal");
        let typed: ToolOutput = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.display, None);
        let output = json!({
            "text": "t",
            "display": {"kind": "bash_output", "output": "o", "truncated": false},
            "truncated": {"totalBytes": 10, "ref": "r"}
        });
        let parsed = tool_output_schema().parse(&output).expect("valid");
        let typed: ToolOutput = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert!(matches!(
            typed.display,
            Some(ToolResultDisplay::BashOutput(_))
        ));
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
    }

    #[test]
    fn untagged_members_resolve_by_their_kind() {
        let displays = [
            json!({"kind": "task_output", "retrievalStatus": "not_ready", "truncated": true}),
            json!({"kind": "respond_to_coordinator", "status": "failed"}),
            json!({"kind": "node_repl_images",
                   "images": [{"base64": "AA==", "mimeType": "image/PNG"}],
                   "app": {"appKey": "k"}, "source": "browser_turn_end"}),
            json!({"kind": "resume_workflow_run", "runId": "r"}),
        ];
        for value in displays {
            let parsed = tool_call_display_schema()
                .parse(&value)
                .expect("valid display");
            let typed: ToolCallDisplay =
                zc_schema::typed::from_value(parsed.clone()).expect("typed");
            assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        }
        assert!(
            !tool_call_display_schema()
                .safe_parse(&json!({"kind": "task_output", "retrievalStatus": "success", "x": 1}))
                .success
        );
        let diff = json!({"kind": "file_diff", "filePath": "a", "additions": 1, "deletions": 0,
                          "structuredPatch": [{"oldStart": 1, "oldLines": 0, "newStart": 1,
                                               "newLines": 1, "lines": ["+a"]}]});
        let typed: ToolResultDisplay =
            zc_schema::typed::from_value(tool_result_display_schema().parse(&diff).expect("valid"))
                .expect("typed");
        assert!(matches!(typed, ToolResultDisplay::FileDiff(_)));
    }

    #[test]
    fn progress_round_trips() {
        let value = json!({"fraction": 0.5, "message": "half", "updatedAt": 7});
        let parsed = tool_progress_schema().parse(&value).expect("valid");
        let typed: ToolProgress = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
    }
}
