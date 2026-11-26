//! Port of `apps/zcode-cli/packages/contracts/src/tools/write.ts`: the Write tool, file writing
//! (reference: file write input / output shape).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `WriteErrorCode`
//! (an `as const` object of strings) is an enum that crosses JSON as the string; `startedAt:
//! Date` is epoch milliseconds; the tool call and result interfaces are plain structs (`name` is
//! always `"Write"`). [`WriteOutput`] also carries the optional `perf` that `WriteOutputSchema`
//! accepts.

use serde::{Deserialize, Serialize};
use zc_json::Maybe;
use zc_schema::{Schema, array, boolean, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use super::performance::{ToolExecutionTelemetry, tool_execution_telemetry_schema};
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of Write.
pub fn write_input_schema() -> Schema {
    object([
        // The absolute path to the file to write.
        (
            "file_path",
            string().describe(
                "The absolute path to the file to write (must be absolute, not relative)",
            ),
        ),
        // The content to write to the file.
        (
            "content",
            string().describe("The content to write to the file"),
        ),
    ])
}

/// The type inferred from [`write_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteInput {
    /// The absolute path.
    pub file_path: String,
    /// The content.
    pub content: String,
}

/// `WriteInputJsonSchema`.
pub fn write_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&write_input_schema())
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// Whether a file was created or updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WriteOutputType {
    /// `"create"`
    #[serde(rename = "create")]
    Create,
    /// `"update"`
    #[serde(rename = "update")]
    Update,
}

/// The result of a write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteOutput {
    /// Whether a new file was created or an existing file was updated.
    #[serde(rename = "type")]
    pub type_: WriteOutputType,
    /// The path to the file that was written.
    pub file_path: String,
    /// The content that was written to the file.
    pub content: String,
    /// Diff patch showing the changes.
    pub structured_patch: Vec<DiffHunk>,
    /// The original file content before the write (null for new files).
    pub original_file: Option<String>,
    /// Git diff information (for remote scenarios).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_diff: Option<GitDiff>,
    /// True when the user edited the proposed content in the permission dialog before
    /// accepting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_modified: Option<bool>,
    /// Execution telemetry (accepted by `WriteOutputSchema`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<ToolExecutionTelemetry>,
}

/// One hunk of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    /// The first old line.
    pub old_start: i64,
    /// How many old lines.
    pub old_lines: i64,
    /// The first new line.
    pub new_start: i64,
    /// How many new lines.
    pub new_lines: i64,
    /// The hunk lines.
    pub lines: Vec<String>,
}

/// `"modified" | "added"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GitDiffStatus {
    /// `"modified"`
    #[serde(rename = "modified")]
    Modified,
    /// `"added"`
    #[serde(rename = "added")]
    Added,
}

/// Git diff information.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiff {
    /// The file.
    pub filename: String,
    /// Modified or added.
    pub status: GitDiffStatus,
    /// Added lines.
    pub additions: i64,
    /// Deleted lines.
    pub deletions: i64,
    /// Changed lines.
    pub changes: i64,
    /// The patch.
    pub patch: String,
    /// GitHub owner/repo when available.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub repository: Maybe<String>,
}

/// `WriteDiffHunkSchema`.
pub fn write_diff_hunk_schema() -> Schema {
    object([
        ("oldStart", number().int()),
        ("oldLines", number().int()),
        ("newStart", number().int()),
        ("newLines", number().int()),
        ("lines", array(string())),
    ])
    .strict()
}

/// `WriteGitDiffSchema`.
pub fn write_git_diff_schema() -> Schema {
    object([
        ("filename", string()),
        ("status", enum_(&["modified", "added"])),
        ("additions", number().int()),
        ("deletions", number().int()),
        ("changes", number().int()),
        ("patch", string()),
        ("repository", string().nullable().optional()),
    ])
    .strict()
}

/// `WriteOutputSchema`.
pub fn write_output_schema() -> Schema {
    object([
        ("type", enum_(&["create", "update"])),
        ("filePath", string()),
        ("content", string()),
        ("structuredPatch", array(write_diff_hunk_schema())),
        ("originalFile", string().nullable()),
        ("gitDiff", write_git_diff_schema().optional()),
        ("userModified", boolean().optional()),
        ("perf", tool_execution_telemetry_schema().optional()),
    ])
    .strict()
}

/// `WriteOutputJsonSchema`.
pub fn write_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&write_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A Write call (`WriteToolCall`; `name` is always `"Write"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: WriteInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Write result (`WriteToolResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct WriteToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: WriteOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

// -----------------------------------------------
// Write Errors
// -----------------------------------------------

/// The error codes of Write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WriteErrorCode {
    /// `FILE_NOT_READ`
    #[serde(rename = "write_file_not_read")]
    FileNotRead,
    /// `PARTIAL_READ`
    #[serde(rename = "write_partial_read")]
    PartialRead,
    /// `STALE_FILE`
    #[serde(rename = "write_stale_file")]
    StaleFile,
    /// `PERMISSION_DENIED`
    #[serde(rename = "write_permission_denied")]
    PermissionDenied,
    /// `SECRET_DETECTED`
    #[serde(rename = "write_secret_detected")]
    SecretDetected,
    /// `IO_ERROR`
    #[serde(rename = "write_io_error")]
    IoError,
    /// `DIRECTORY_NOT_FOUND`
    #[serde(rename = "write_directory_not_found")]
    DirectoryNotFound,
}

impl WriteErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            WriteErrorCode::FileNotRead => "write_file_not_read",
            WriteErrorCode::PartialRead => "write_partial_read",
            WriteErrorCode::StaleFile => "write_stale_file",
            WriteErrorCode::PermissionDenied => "write_permission_denied",
            WriteErrorCode::SecretDetected => "write_secret_detected",
            WriteErrorCode::IoError => "write_io_error",
            WriteErrorCode::DirectoryNotFound => "write_directory_not_found",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_write_input`).
        assert_eq!(
            serde_json::to_string(&write_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to write (must be absolute, not relative)"},"content":{"type":"string","description":"The content to write to the file"}},"required":["file_path","content"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
