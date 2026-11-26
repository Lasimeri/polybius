//! Port of `apps/zcode-cli/packages/contracts/src/tools/glob.ts`: the Glob tool, file pattern
//! matching (reference: glob-style file matching tool).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `GlobErrorCode` (an
//! `as const` object of strings) is an enum that crosses JSON as the string; `startedAt: Date` is
//! epoch milliseconds; the tool call and result interfaces are plain structs (`name` is always
//! `"Glob"`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of Glob.
pub fn glob_input_schema() -> Schema {
    object([
        // The glob pattern to match files against.
        (
            "pattern",
            string().describe("The glob pattern to match files against"),
        ),
        // Optional directory to search. Defaults to the current working directory.
        (
            "path",
            string().optional().describe(
                "The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided.",
            ),
        ),
    ])
}

/// The type inferred from [`glob_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobInput {
    /// The glob pattern.
    pub pattern: String,
    /// The directory to search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// `GlobInputJsonSchema`.
pub fn glob_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&glob_input_schema())
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// The result of a Glob call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobOutput {
    /// How long the search took.
    pub duration_ms: i64,
    /// How many files matched.
    pub num_files: i64,
    /// The matching files.
    pub filenames: Vec<String>,
    /// Whether the list was cut.
    pub truncated: bool,
}

/// `GlobOutputSchema`.
pub fn glob_output_schema() -> Schema {
    object([
        ("durationMs", number().int().nonnegative()),
        ("numFiles", number().int().nonnegative()),
        ("filenames", array(string())),
        ("truncated", boolean()),
    ])
    .strict()
}

/// `GlobOutputJsonSchema`.
pub fn glob_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&glob_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A Glob call (`GlobToolCall`; `name` is always `"Glob"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: GlobInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Glob result (`GlobToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: GlobOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

// -----------------------------------------------
// Glob Errors
// -----------------------------------------------

/// The error codes of Glob.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlobErrorCode {
    /// `INVALID_PATTERN`
    #[serde(rename = "glob_invalid_pattern")]
    InvalidPattern,
    /// `INVALID_PATH`
    #[serde(rename = "glob_invalid_path")]
    InvalidPath,
    /// `PERMISSION_DENIED`
    #[serde(rename = "glob_permission_denied")]
    PermissionDenied,
    /// `IO_ERROR`
    #[serde(rename = "glob_io_error")]
    IoError,
}

impl GlobErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            GlobErrorCode::InvalidPattern => "glob_invalid_pattern",
            GlobErrorCode::InvalidPath => "glob_invalid_path",
            GlobErrorCode::PermissionDenied => "glob_permission_denied",
            GlobErrorCode::IoError => "glob_io_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_glob_input`).
        assert_eq!(
            serde_json::to_string(&glob_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"pattern":{"type":"string","description":"The glob pattern to match files against"},"path":{"type":"string","description":"The directory to search in. If not specified, the current working directory will be used. IMPORTANT: Omit this field to use the default directory. DO NOT enter \"undefined\" or \"null\" - simply omit it for the default behavior. Must be a valid directory path if provided."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
