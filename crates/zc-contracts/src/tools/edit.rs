//! Port of `apps/zcode-cli/packages/contracts/src/tools/edit.ts`: the Edit tool, file editing
//! (reference: file edit input / output shape).
//!
//! Differences from the TypeScript:
//! - The `*JsonSchema` constants are functions; `EditErrorCode` (an `as const` object of
//!   numbers) is an enum that crosses JSON as the number.
//! - [`EditOutput`] is the `EditOutput` interface plus the optional `perf` that
//!   `EditOutputSchema` accepts (the interface omits it, the result carries it).
//! - `startedAt: Date` is epoch milliseconds, an ISO string in JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_schema::{Schema, array, boolean, enum_, number, object, preprocess, string};

use super::json_schema::to_tool_json_schema;
use super::performance::{ToolExecutionTelemetry, tool_execution_telemetry_schema};
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

const TRUE_BOOLEAN_STRINGS: [&str; 5] = ["true", "1", "yes", "y", "on"];
const FALSE_BOOLEAN_STRINGS: [&str; 5] = ["false", "0", "no", "n", "off"];

// -----------------------------------------------
// Input Schema
// -----------------------------------------------

/// The input of the Edit tool.
pub fn edit_input_schema() -> Schema {
    object([
        // The absolute path to the file to modify.
        (
            "file_path",
            string().describe("The absolute path to the file to modify"),
        ),
        // The text to replace.
        ("old_string", string().describe("The text to replace")),
        // The text to replace it with (must be different from old_string).
        (
            "new_string",
            string().describe("The text to replace it with (must be different from old_string)"),
        ),
        // Replace all occurrences of old_string (default false).
        (
            "replace_all",
            semantic_boolean()
                .optional()
                .default_(false)
                .describe("Replace all occurrences of old_string (default false)"),
        ),
    ])
}

/// The type inferred from [`edit_input_schema`] (`replace_all` defaults to false).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditInput {
    pub file_path: String,
    pub old_string: String,
    pub new_string: String,
    #[serde(default)]
    pub replace_all: bool,
}

/// `EditInputJsonSchema`.
pub fn edit_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&edit_input_schema())
}

// -----------------------------------------------
// Output Types
// -----------------------------------------------

/// The result of an edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOutput {
    /// The file path that was edited.
    pub file_path: String,
    /// The original string that was replaced.
    pub old_string: String,
    /// The new string that replaced it.
    pub new_string: String,
    /// The original file contents before editing.
    pub original_file: String,
    /// Diff patch showing the changes.
    pub structured_patch: Vec<DiffHunk>,
    /// Whether the user modified the proposed changes.
    pub user_modified: bool,
    /// Whether all occurrences were replaced.
    pub replace_all: bool,
    /// Matching strategy used to find oldString. Exact is expected for normal edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_strategy: Option<String>,
    /// Number of candidate positions observed by the selected match strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_candidate_count: Option<i64>,
    /// Git diff information (for remote scenarios).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_diff: Option<GitDiff>,
    /// Execution telemetry (accepted by `EditOutputSchema`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<ToolExecutionTelemetry>,
}

/// One hunk of the edit's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub old_start: i64,
    pub old_lines: i64,
    pub new_start: i64,
    pub new_lines: i64,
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
    pub filename: String,
    pub status: GitDiffStatus,
    pub additions: i64,
    pub deletions: i64,
    pub changes: i64,
    pub patch: String,
    /// GitHub owner/repo when available.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub repository: zc_json::Maybe<String>,
}

pub fn edit_diff_hunk_schema() -> Schema {
    object([
        ("oldStart", number().int()),
        ("oldLines", number().int()),
        ("newStart", number().int()),
        ("newLines", number().int()),
        ("lines", array(string())),
    ])
    .strict()
}

pub fn edit_git_diff_schema() -> Schema {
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

pub fn edit_output_schema() -> Schema {
    object([
        ("filePath", string()),
        ("oldString", string()),
        ("newString", string()),
        ("originalFile", string()),
        ("structuredPatch", array(edit_diff_hunk_schema())),
        ("userModified", boolean()),
        ("replaceAll", boolean()),
        ("matchStrategy", string().optional()),
        (
            "matchCandidateCount",
            number().int().nonnegative().optional(),
        ),
        ("gitDiff", edit_git_diff_schema().optional()),
        ("perf", tool_execution_telemetry_schema().optional()),
    ])
    .strict()
}

/// `EditOutputJsonSchema`.
pub fn edit_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&edit_output_schema())
}

// -----------------------------------------------
// Tool Call Structure
// -----------------------------------------------

/// The `name: "Edit"` of [`EditToolCall`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum EditToolName {
    /// `"Edit"`
    #[default]
    Edit,
}

/// One call of the Edit tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditToolCall {
    pub id: ToolCallId,
    pub name: EditToolName,
    pub input: EditInput,
    pub trace_id: TraceId,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
}

/// The result of one call of the Edit tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditToolResult {
    pub tool_call_id: ToolCallId,
    pub output: EditOutput,
    pub trace_id: TraceId,
    pub duration_ms: i64,
}

// -----------------------------------------------
// Edit Errors
// -----------------------------------------------

/// The error codes of the Edit handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditErrorCode {
    /// `NO_CHANGE: 1`
    NoChange,
    /// `FILE_EXISTS_NO_OLD_STRING: 3`
    FileExistsNoOldString,
    /// `FILE_NOT_EXIST: 4`
    FileNotExist,
    /// `NOTEBOOK_FILE: 5`
    NotebookFile,
    /// `FILE_NOT_READ: 6`
    FileNotRead,
    /// `STALE_FILE: 7`
    StaleFile,
    /// `OLD_STRING_NOT_FOUND: 8`
    OldStringNotFound,
    /// `AMBIGUOUS_REPLACE: 9`
    AmbiguousReplace,
    /// `FILE_TOO_LARGE: 10`
    FileTooLarge,
    /// `INVALID_PATH: 13`
    InvalidPath,
}

impl EditErrorCode {
    /// Every code with its key, in declaration order (the `EditErrorCode` object).
    pub const ALL: [(&'static str, EditErrorCode); 10] = [
        ("NO_CHANGE", EditErrorCode::NoChange),
        (
            "FILE_EXISTS_NO_OLD_STRING",
            EditErrorCode::FileExistsNoOldString,
        ),
        ("FILE_NOT_EXIST", EditErrorCode::FileNotExist),
        ("NOTEBOOK_FILE", EditErrorCode::NotebookFile),
        ("FILE_NOT_READ", EditErrorCode::FileNotRead),
        ("STALE_FILE", EditErrorCode::StaleFile),
        ("OLD_STRING_NOT_FOUND", EditErrorCode::OldStringNotFound),
        ("AMBIGUOUS_REPLACE", EditErrorCode::AmbiguousReplace),
        ("FILE_TOO_LARGE", EditErrorCode::FileTooLarge),
        ("INVALID_PATH", EditErrorCode::InvalidPath),
    ];

    /// The number of the code.
    pub fn as_i64(self) -> i64 {
        match self {
            EditErrorCode::NoChange => 1,
            EditErrorCode::FileExistsNoOldString => 3,
            EditErrorCode::FileNotExist => 4,
            EditErrorCode::NotebookFile => 5,
            EditErrorCode::FileNotRead => 6,
            EditErrorCode::StaleFile => 7,
            EditErrorCode::OldStringNotFound => 8,
            EditErrorCode::AmbiguousReplace => 9,
            EditErrorCode::FileTooLarge => 10,
            EditErrorCode::InvalidPath => 13,
        }
    }

    /// The code of a number, `None` for any other number.
    pub fn from_i64(value: i64) -> Option<Self> {
        EditErrorCode::ALL
            .iter()
            .map(|(_, code)| *code)
            .find(|code| code.as_i64() == value)
    }
}

impl Serialize for EditErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.as_i64())
    }
}

impl<'de> Deserialize<'de> for EditErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = i64::deserialize(deserializer)?;
        EditErrorCode::from_i64(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid edit error code {value}")))
    }
}

/// `semanticBoolean()`: a boolean that also accepts `1` / `0` and the strings true/1/yes/y/on
/// and false/0/no/n/off (trimmed, any case).
fn semantic_boolean() -> Schema {
    preprocess(
        |value| match value {
            Value::Number(number) => match number.as_f64() {
                Some(1.0) => Value::Bool(true),
                Some(0.0) => Value::Bool(false),
                _ => value.clone(),
            },
            Value::String(text) => {
                let normalized = text.trim_matches(is_js_whitespace).to_lowercase();
                if TRUE_BOOLEAN_STRINGS.contains(&normalized.as_str()) {
                    Value::Bool(true)
                } else if FALSE_BOOLEAN_STRINGS.contains(&normalized.as_str()) {
                    Value::Bool(false)
                } else {
                    value.clone()
                }
            }
            _ => value.clone(),
        },
        boolean(),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(schema: JsonSchema) -> String {
        serde_json::to_string(&Value::Object(schema)).expect("serializes")
    }

    /// The golden text of `tool_edit_input` in crates/zc-schema/tests/zod_golden.rs.
    #[test]
    fn the_input_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(edit_input_json_schema()),
            r##"{"type":"object","properties":{"file_path":{"type":"string","description":"The absolute path to the file to modify"},"old_string":{"type":"string","description":"The text to replace"},"new_string":{"type":"string","description":"The text to replace it with (must be different from old_string)"},"replace_all":{"type":"boolean","default":false,"description":"Replace all occurrences of old_string (default false)"}},"required":["file_path","old_string","new_string"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    /// Printed by `./x js lanes/f05/obs-tools.mjs lines` (edit:EditOutputJsonSchema).
    #[test]
    fn the_output_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(edit_output_json_schema()),
            r##"{"type":"object","properties":{"filePath":{"type":"string"},"oldString":{"type":"string"},"newString":{"type":"string"},"originalFile":{"type":"string"},"structuredPatch":{"type":"array","items":{"type":"object","properties":{"oldStart":{"type":"integer"},"oldLines":{"type":"integer"},"newStart":{"type":"integer"},"newLines":{"type":"integer"},"lines":{"type":"array","items":{"type":"string"}}},"required":["oldStart","oldLines","newStart","newLines","lines"],"additionalProperties":false}},"userModified":{"type":"boolean"},"replaceAll":{"type":"boolean"},"matchStrategy":{"type":"string"},"matchCandidateCount":{"type":"integer","minimum":0},"gitDiff":{"type":"object","properties":{"filename":{"type":"string"},"status":{"type":"string","enum":["modified","added"]},"additions":{"type":"integer"},"deletions":{"type":"integer"},"changes":{"type":"integer"},"patch":{"type":"string"},"repository":{"type":["string","null"]}},"required":["filename","status","additions","deletions","changes","patch"],"additionalProperties":false},"perf":{"type":"object","properties":{"totalMs":{"type":"integer","minimum":0},"permissionWaitMs":{"type":"integer","minimum":0},"detail":{"oneOf":[{"type":"object","properties":{"kind":{"type":"string","const":"command"},"command":{"type":"object","properties":{"runMs":{"type":"integer","minimum":0},"firstOutputMs":{"type":"integer","minimum":0},"noOutputMs":{"type":"integer","minimum":0},"exitCode":{"type":"integer"},"timedOut":{"type":"boolean"},"outputBytes":{"type":"integer","minimum":0},"category":{"type":"string","maxLength":64},"name":{"type":"string","maxLength":128},"count":{"type":"integer","minimum":0},"status":{"type":"string","enum":["completed","failed","timed_out","cancelled","spawn_error","backgrounded"]},"hash":{"type":"string","pattern":"^[a-f0-9]{16}$"}},"required":["status"],"additionalProperties":false}},"required":["kind","command"],"additionalProperties":false},{"type":"object","properties":{"kind":{"type":"string","const":"filesystem"},"filesystem":{"type":"object","properties":{"readMs":{"type":"integer","minimum":0},"writeMs":{"type":"integer","minimum":0},"fileCount":{"type":"integer","minimum":0},"totalBytes":{"type":"integer","minimum":0},"maxFileBytes":{"type":"integer","minimum":0},"workspaceKind":{"type":"string","enum":["local","remote","unknown"]}},"additionalProperties":false}},"required":["kind","filesystem"],"additionalProperties":false},{"type":"object","properties":{"kind":{"type":"string","const":"patch"},"filesystem":{"type":"object","properties":{"readMs":{"type":"integer","minimum":0},"writeMs":{"type":"integer","minimum":0},"fileCount":{"type":"integer","minimum":0},"totalBytes":{"type":"integer","minimum":0},"maxFileBytes":{"type":"integer","minimum":0},"workspaceKind":{"type":"string","enum":["local","remote","unknown"]}},"additionalProperties":false},"patch":{"type":"object","properties":{"matchMs":{"type":"integer","minimum":0},"hunkCount":{"type":"integer","minimum":0},"matchAttempts":{"type":"integer","minimum":0}},"additionalProperties":false}},"required":["kind","filesystem","patch"],"additionalProperties":false}]}},"additionalProperties":false}},"required":["filePath","oldString","newString","originalFile","structuredPatch","userModified","replaceAll"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn exports_the_handler_error_codes_from_one_source() {
        let pairs: Vec<(&str, i64)> = EditErrorCode::ALL
            .iter()
            .map(|(key, code)| (*key, code.as_i64()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("NO_CHANGE", 1),
                ("FILE_EXISTS_NO_OLD_STRING", 3),
                ("FILE_NOT_EXIST", 4),
                ("NOTEBOOK_FILE", 5),
                ("FILE_NOT_READ", 6),
                ("STALE_FILE", 7),
                ("OLD_STRING_NOT_FOUND", 8),
                ("AMBIGUOUS_REPLACE", 9),
                ("FILE_TOO_LARGE", 10),
                ("INVALID_PATH", 13),
            ]
        );
        assert_eq!(EditErrorCode::from_i64(2), None);
    }

    #[test]
    fn replace_all_accepts_semantic_booleans_and_defaults_to_false() {
        let schema = edit_input_schema();
        let parse = |replace_all: Option<Value>| {
            let mut input = json!({ "file_path": "/a", "old_string": "x", "new_string": "y" });
            if let Some(value) = replace_all {
                input["replace_all"] = value;
            }
            zc_schema::zod3::safe_parse(&schema, &input)
                .data
                .map(|data| data["replace_all"].clone())
        };
        assert_eq!(parse(None), Some(json!(false)));
        assert_eq!(parse(Some(json!(" YES "))), Some(json!(true)));
        assert_eq!(parse(Some(json!("off"))), Some(json!(false)));
        assert_eq!(parse(Some(json!(1))), Some(json!(true)));
        assert_eq!(parse(Some(json!(2))), None);
        assert_eq!(parse(Some(json!("maybe"))), None);
    }
}
