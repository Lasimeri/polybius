//! Port of `apps/zcode-cli/packages/contracts/src/tools/apply-patch.ts`: the ApplyPatch tool,
//! structured patch editing.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions;
//! `ApplyPatchErrorCode` (an `as const` object of strings) is an enum that crosses JSON as the
//! string; `startedAt: Date` is epoch milliseconds; the tool call and result interfaces are plain
//! structs (`name` is always `"ApplyPatch"`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, enum_, number, object, string};

use super::edit::{DiffHunk, edit_diff_hunk_schema};
use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

/// The input of ApplyPatch.
pub fn apply_patch_input_schema() -> Schema {
    object([(
        "patch_text",
        string().describe("The full structured patch text to apply"),
    )])
    .strict()
}

/// The type inferred from [`apply_patch_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyPatchInput {
    /// The patch text.
    pub patch_text: String,
}

/// `ApplyPatchInputJsonSchema`.
pub fn apply_patch_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&apply_patch_input_schema())
}

/// `ApplyPatchFileChangeSchema`.
pub fn apply_patch_file_change_schema() -> Schema {
    object([
        ("filePath", string()),
        ("type", enum_(&["add", "update", "delete", "move"])),
        ("movePath", string().optional()),
        ("structuredPatch", array(edit_diff_hunk_schema())),
        ("additions", number().int().nonnegative()),
        ("deletions", number().int().nonnegative()),
    ])
    .strict()
}

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApplyPatchFileChangeType {
    /// `"add"`
    #[serde(rename = "add")]
    Add,
    /// `"update"`
    #[serde(rename = "update")]
    Update,
    /// `"delete"`
    #[serde(rename = "delete")]
    Delete,
    /// `"move"`
    #[serde(rename = "move")]
    Move,
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPatchFileChange {
    /// The file.
    pub file_path: String,
    /// What happened.
    #[serde(rename = "type")]
    pub type_: ApplyPatchFileChangeType,
    /// The destination of a move.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_path: Option<String>,
    /// The file's hunks.
    pub structured_patch: Vec<DiffHunk>,
    /// Added lines.
    pub additions: i64,
    /// Deleted lines.
    pub deletions: i64,
}

/// The result of a patch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPatchOutput {
    /// The changed files.
    pub files: Vec<ApplyPatchFileChange>,
    /// All hunks.
    pub structured_patch: Vec<DiffHunk>,
    /// A summary.
    pub summary: String,
}

/// `ApplyPatchOutputSchema`.
pub fn apply_patch_output_schema() -> Schema {
    object([
        ("files", array(apply_patch_file_change_schema())),
        ("structuredPatch", array(edit_diff_hunk_schema())),
        ("summary", string()),
    ])
    .strict()
}

/// `ApplyPatchOutputJsonSchema`.
pub fn apply_patch_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&apply_patch_output_schema())
}

/// An ApplyPatch call (`ApplyPatchToolCall`; `name` is always `"ApplyPatch"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyPatchToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: ApplyPatchInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// An ApplyPatch result (`ApplyPatchToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyPatchToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: ApplyPatchOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

/// The error codes of ApplyPatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApplyPatchErrorCode {
    /// `INVALID_PATCH`
    #[serde(rename = "apply_patch_invalid_patch")]
    InvalidPatch,
    /// `EMPTY_PATCH`
    #[serde(rename = "apply_patch_empty_patch")]
    EmptyPatch,
    /// `FILE_NOT_EXIST`
    #[serde(rename = "apply_patch_file_not_exist")]
    FileNotExist,
    /// `FILE_EXISTS`
    #[serde(rename = "apply_patch_file_exists")]
    FileExists,
    /// `HUNK_NOT_FOUND`
    #[serde(rename = "apply_patch_hunk_not_found")]
    HunkNotFound,
    /// `IO_ERROR`
    #[serde(rename = "apply_patch_io_error")]
    IoError,
}

impl ApplyPatchErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ApplyPatchErrorCode::InvalidPatch => "apply_patch_invalid_patch",
            ApplyPatchErrorCode::EmptyPatch => "apply_patch_empty_patch",
            ApplyPatchErrorCode::FileNotExist => "apply_patch_file_not_exist",
            ApplyPatchErrorCode::FileExists => "apply_patch_file_exists",
            ApplyPatchErrorCode::HunkNotFound => "apply_patch_hunk_not_found",
            ApplyPatchErrorCode::IoError => "apply_patch_io_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_apply_patch_input`).
        assert_eq!(
            serde_json::to_string(&apply_patch_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"patch_text":{"type":"string","description":"The full structured patch text to apply"}},"required":["patch_text"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
