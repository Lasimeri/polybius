//! Port of `apps/zcode-cli/packages/contracts/src/tools/grep.ts`: the Grep tool, content search
//! (reference: grep-style search tool).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `GrepOutputMode`
//! and `GrepErrorCode` (`as const` objects of strings) are enums that cross JSON as the string;
//! `startedAt: Date` is epoch milliseconds; the tool call and result interfaces are plain structs
//! (`name` is always `"Grep"`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

/// The output modes of Grep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GrepOutputMode {
    /// `Content`
    #[serde(rename = "content")]
    Content,
    /// `FilesWithMatches`
    #[serde(rename = "files_with_matches")]
    FilesWithMatches,
    /// `Count`
    #[serde(rename = "count")]
    Count,
}

impl GrepOutputMode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            GrepOutputMode::Content => "content",
            GrepOutputMode::FilesWithMatches => "files_with_matches",
            GrepOutputMode::Count => "count",
        }
    }
}

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of Grep.
pub fn grep_input_schema() -> Schema {
    object([
        // Ripgrep-compatible regular expression pattern to search for in file contents.
        (
            "pattern",
            string().describe("The regular expression pattern to search for in file contents"),
        ),
        // Optional file or directory to search. Defaults to the current working directory.
        (
            "path",
            string().optional().describe(
                "File or directory to search in (rg PATH). Defaults to current working directory.",
            ),
        ),
        // Glob pattern to filter files.
        (
            "glob",
            string().optional().describe(
                "Glob pattern to filter files (e.g. \"*.js\", \"*.{ts,tsx}\") - maps to rg --glob",
            ),
        ),
        (
            "output_mode",
            enum_(&["content", "files_with_matches", "count"]).optional().describe(
                "Output mode: \"content\" shows matching lines (supports -A/-B/-C context, -n line numbers, head_limit), \"files_with_matches\" shows file paths (supports head_limit), \"count\" shows match counts (supports head_limit). Defaults to \"files_with_matches\".",
            ),
        ),
        (
            "-B",
            number().optional().describe(
                "Number of lines to show before each match (rg -B). Requires output_mode: \"content\", ignored otherwise.",
            ),
        ),
        (
            "-A",
            number().optional().describe(
                "Number of lines to show after each match (rg -A). Requires output_mode: \"content\", ignored otherwise.",
            ),
        ),
        ("-C", number().optional().describe("Alias for context.")),
        (
            "context",
            number().optional().describe(
                "Number of lines to show before and after each match (rg -C). Requires output_mode: \"content\", ignored otherwise.",
            ),
        ),
        (
            "-n",
            boolean().optional().describe(
                "Show line numbers in output (rg -n). Requires output_mode: \"content\", ignored otherwise. Defaults to true.",
            ),
        ),
        (
            "-i",
            boolean().optional().describe("Case insensitive search (rg -i)"),
        ),
        (
            "-o",
            boolean().optional().describe(
                "Print only the matched (non-empty) parts of each matching line, one match per output line (rg -o / --only-matching). Requires output_mode: \"content\", ignored otherwise. Defaults to false.",
            ),
        ),
        (
            "type",
            string().optional().describe(
                "File type to search (rg --type). Common types: js, py, rust, go, java, etc. More efficient than include for standard file types.",
            ),
        ),
        (
            "head_limit",
            number().optional().describe(
                "Limit output to first N lines/entries, equivalent to \"| head -N\". Works across all output modes: content (limits output lines), files_with_matches (limits file paths), count (limits count entries). Defaults to 250 when unspecified. Pass 0 for unlimited (use sparingly \u{2014} large result sets waste context).",
            ),
        ),
        (
            "offset",
            number().optional().describe(
                "Skip first N lines/entries before applying head_limit, equivalent to \"| tail -n +N | head -N\". Works across all output modes. Defaults to 0.",
            ),
        ),
        (
            "multiline",
            boolean().optional().describe(
                "Enable multiline mode where . matches newlines and patterns can span lines (rg -U --multiline-dotall). Default: false.",
            ),
        ),
    ])
}

/// The type inferred from [`grep_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrepInput {
    /// The regular expression.
    pub pattern: String,
    /// The file or directory to search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The file glob.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glob: Option<String>,
    /// The output mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mode: Option<GrepOutputMode>,
    /// Lines before each match.
    #[serde(
        rename = "-B",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub before: Option<f64>,
    /// Lines after each match.
    #[serde(
        rename = "-A",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub after: Option<f64>,
    /// Alias for context.
    #[serde(
        rename = "-C",
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub context_alias: Option<f64>,
    /// Lines around each match.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub context: Option<f64>,
    /// Show line numbers.
    #[serde(rename = "-n", default, skip_serializing_if = "Option::is_none")]
    pub line_numbers: Option<bool>,
    /// Case insensitive.
    #[serde(rename = "-i", default, skip_serializing_if = "Option::is_none")]
    pub case_insensitive: Option<bool>,
    /// Only the matched parts.
    #[serde(rename = "-o", default, skip_serializing_if = "Option::is_none")]
    pub only_matching: Option<bool>,
    /// The file type.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// Limit of lines or entries.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub head_limit: Option<f64>,
    /// Lines or entries to skip.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub offset: Option<f64>,
    /// Multiline mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiline: Option<bool>,
}

/// `GrepInputJsonSchema`.
pub fn grep_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&grep_input_schema())
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// The result of a Grep call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrepOutput {
    /// The output mode.
    pub mode: GrepOutputMode,
    /// How long the search took.
    pub duration_ms: i64,
    /// How many files matched.
    pub num_files: i64,
    /// The matching files.
    pub filenames: Vec<String>,
    /// The matching lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// How many lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_lines: Option<i64>,
    /// How many matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_matches: Option<i64>,
    /// Whether the output was cut.
    pub truncated: bool,
    /// The limit applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_limit: Option<i64>,
    /// The offset applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_offset: Option<i64>,
}

/// `GrepOutputSchema`.
pub fn grep_output_schema() -> Schema {
    object([
        ("mode", enum_(&["content", "files_with_matches", "count"])),
        ("durationMs", number().int().nonnegative()),
        ("numFiles", number().int().nonnegative()),
        ("filenames", array(string())),
        ("content", string().optional()),
        ("numLines", number().int().nonnegative().optional()),
        ("numMatches", number().int().nonnegative().optional()),
        ("truncated", boolean()),
        ("appliedLimit", number().int().nonnegative().optional()),
        ("appliedOffset", number().int().nonnegative().optional()),
    ])
    .strict()
}

/// `GrepOutputJsonSchema`.
pub fn grep_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&grep_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// A Grep call (`GrepToolCall`; `name` is always `"Grep"`).
#[derive(Debug, Clone, PartialEq)]
pub struct GrepToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: GrepInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Grep result (`GrepToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: GrepOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

// -----------------------------------------------
// Grep Errors
// -----------------------------------------------

/// The error codes of Grep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GrepErrorCode {
    /// `INVALID_PATTERN`
    #[serde(rename = "grep_invalid_pattern")]
    InvalidPattern,
    /// `INVALID_PATH`
    #[serde(rename = "grep_invalid_path")]
    InvalidPath,
    /// `PERMISSION_DENIED`
    #[serde(rename = "grep_permission_denied")]
    PermissionDenied,
    /// `TOO_LARGE`
    #[serde(rename = "grep_too_large")]
    TooLarge,
    /// `CANCELLED`
    #[serde(rename = "grep_cancelled")]
    Cancelled,
    /// `IO_ERROR`
    #[serde(rename = "grep_io_error")]
    IoError,
}

impl GrepErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            GrepErrorCode::InvalidPattern => "grep_invalid_pattern",
            GrepErrorCode::InvalidPath => "grep_invalid_path",
            GrepErrorCode::PermissionDenied => "grep_permission_denied",
            GrepErrorCode::TooLarge => "grep_too_large",
            GrepErrorCode::Cancelled => "grep_cancelled",
            GrepErrorCode::IoError => "grep_io_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_grep_input`).
        let expected = r##"{"type":"object","properties":{"pattern":{"type":"string","description":"The regular expression pattern to search for in file contents"},"path":{"type":"string","description":"File or directory to search in (rg PATH). Defaults to current working directory."},"glob":{"type":"string","description":"Glob pattern to filter files (e.g. \"*.js\", \"*.{ts,tsx}\") - maps to rg --glob"},"output_mode":{"type":"string","enum":["content","files_with_matches","count"],"description":"Output mode: \"content\" shows matching lines (supports -A/-B/-C context, -n line numbers, head_limit), \"files_with_matches\" shows file paths (supports head_limit), \"count\" shows match counts (supports head_limit). Defaults to \"files_with_matches\"."},"-B":{"type":"number","description":"Number of lines to show before each match (rg -B). Requires output_mode: \"content\", ignored otherwise."},"-A":{"type":"number","description":"Number of lines to show after each match (rg -A). Requires output_mode: \"content\", ignored otherwise."},"-C":{"type":"number","description":"Alias for context."},"context":{"type":"number","description":"Number of lines to show before and after each match (rg -C). Requires output_mode: \"content\", ignored otherwise."},"-n":{"type":"boolean","description":"Show line numbers in output (rg -n). Requires output_mode: \"content\", ignored otherwise. Defaults to true."},"-i":{"type":"boolean","description":"Case insensitive search (rg -i)"},"-o":{"type":"boolean","description":"Print only the matched (non-empty) parts of each matching line, one match per output line (rg -o / --only-matching). Requires output_mode: \"content\", ignored otherwise. Defaults to false."},"type":{"type":"string","description":"File type to search (rg --type). Common types: js, py, rust, go, java, etc. More efficient than include for standard file types."},"head_limit":{"type":"number","description":"Limit output to first N lines/entries, equivalent to \"| head -N\". Works across all output modes: content (limits output lines), files_with_matches (limits file paths), count (limits count entries). Defaults to 250 when unspecified. Pass 0 for unlimited (use sparingly @EM@ large result sets waste context)."},"offset":{"type":"number","description":"Skip first N lines/entries before applying head_limit, equivalent to \"| tail -n +N | head -N\". Works across all output modes. Defaults to 0."},"multiline":{"type":"boolean","description":"Enable multiline mode where . matches newlines and patterns can span lines (rg -U --multiline-dotall). Default: false."}},"required":["pattern"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&grep_input_json_schema()).expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }
}
