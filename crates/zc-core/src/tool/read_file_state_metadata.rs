//! Port of `apps/zcode-cli/packages/core/src/tool/read-file-state-metadata.ts` (161 lines): the
//! read-file state a completed Read, Write or Edit saves in its tool part
//! (`metadata.readFileState`), so that a reopened session restores what the model had seen
//! (`agent::read_file_state_hydrator`).
//!
//! Differences:
//! - The numbers are JavaScript numbers (`f64`); [`PersistedReadFileStateMetadata::to_value`]
//!   prints whole numbers as integers (`zc_json::number::canonical`), as `JSON.stringify` does.
//! - `createReadFileStateMetadata` looks the entry up with the Read input's `offset` and `limit`
//!   as written; a fractional one (which the Read handler refuses before it reads) finds no
//!   entry here (the read-file state keys hold whole numbers), so no metadata, as the original
//!   finds none for a key the handler never set.
//! - `isPersistedReadFileStateTool` omits `FillWorkflowHole`, as the original does (its parse
//!   refuses such a record although the type names it).

use serde_json::{Map, Value};
use zc_contracts::tools::read::ReadOutput;

use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::read_file_state::create_read_file_state_key;
use crate::tool::types::{ReadFileStateEntry, ReadFileStateMap};

/// `READ_FILE_STATE_METADATA_SCHEMA_VERSION`.
pub const READ_FILE_STATE_METADATA_SCHEMA_VERSION: i64 = 1;

/// `PersistedReadFileStateTool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PersistedReadFileStateTool {
    /// Read.
    Read,
    /// Write.
    Write,
    /// Edit.
    Edit,
    /// CreateWorkflow (an inline draft).
    CreateWorkflow,
    /// AmendWorkflow (an inline draft).
    AmendWorkflow,
    /// FillWorkflowHole (a fill file).
    FillWorkflowHole,
}

impl PersistedReadFileStateTool {
    /// The tool name.
    pub fn as_str(self) -> &'static str {
        match self {
            PersistedReadFileStateTool::Read => "Read",
            PersistedReadFileStateTool::Write => "Write",
            PersistedReadFileStateTool::Edit => "Edit",
            PersistedReadFileStateTool::CreateWorkflow => "CreateWorkflow",
            PersistedReadFileStateTool::AmendWorkflow => "AmendWorkflow",
            PersistedReadFileStateTool::FillWorkflowHole => "FillWorkflowHole",
        }
    }

    /// `isPersistedReadFileStateTool`: every name but `FillWorkflowHole` (the original's own
    /// gap).
    fn parse(value: &str) -> Option<PersistedReadFileStateTool> {
        match value {
            "Read" => Some(PersistedReadFileStateTool::Read),
            "Write" => Some(PersistedReadFileStateTool::Write),
            "Edit" => Some(PersistedReadFileStateTool::Edit),
            "CreateWorkflow" => Some(PersistedReadFileStateTool::CreateWorkflow),
            "AmendWorkflow" => Some(PersistedReadFileStateTool::AmendWorkflow),
            _ => None,
        }
    }
}

/// `PersistedReadFileStateMetadata` (schema version 1).
#[derive(Debug, Clone, PartialEq)]
pub struct PersistedReadFileStateMetadata {
    /// The tool that saw the file.
    pub tool: PersistedReadFileStateTool,
    /// The file.
    pub path: String,
    /// What it saw.
    pub content: String,
    /// The first line of a range read.
    pub offset: Option<f64>,
    /// The line count of a range read.
    pub limit: Option<f64>,
    /// The tool cut the view short.
    pub is_partial_view: bool,
    /// When (epoch ms).
    pub read_at_ms: f64,
    /// The adapter's revision.
    pub revision_id: String,
    /// The modification time (ms).
    pub mtime_ms: f64,
    /// The size.
    pub size_bytes: f64,
}

impl PersistedReadFileStateMetadata {
    /// The record as the original writes it: `schemaVersion, tool, path, content, offset?,
    /// limit?, isPartialView, readAtMs, revisionId, mtimeMs, sizeBytes`.
    pub fn to_value(&self) -> Value {
        let number = |n: f64| {
            zc_json::number::canonical(n)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        };
        let mut out = Map::new();
        out.insert(
            "schemaVersion".to_string(),
            Value::from(READ_FILE_STATE_METADATA_SCHEMA_VERSION),
        );
        out.insert("tool".to_string(), Value::from(self.tool.as_str()));
        out.insert("path".to_string(), Value::from(self.path.clone()));
        out.insert("content".to_string(), Value::from(self.content.clone()));
        if let Some(offset) = self.offset {
            out.insert("offset".to_string(), number(offset));
        }
        if let Some(limit) = self.limit {
            out.insert("limit".to_string(), number(limit));
        }
        out.insert(
            "isPartialView".to_string(),
            Value::from(self.is_partial_view),
        );
        out.insert("readAtMs".to_string(), number(self.read_at_ms));
        out.insert(
            "revisionId".to_string(),
            Value::from(self.revision_id.clone()),
        );
        out.insert("mtimeMs".to_string(), number(self.mtime_ms));
        out.insert("sizeBytes".to_string(), number(self.size_bytes));
        Value::Object(out)
    }
}

/// `createReadFileStateMetadata`: only a Read whose output is `text` or `file_unchanged` (by
/// `ReadOutputSchema`) records its entry, looked up under `(output.filePath, input.offset ?? 1,
/// input.limit)`.
pub fn create_read_file_state_metadata(
    completed_at_ms: i64,
    output: &Value,
    read_file_state: Option<&ReadFileStateMap>,
    tool_input: &Value,
    tool_name: &str,
) -> Option<PersistedReadFileStateMetadata> {
    if tool_name != "Read" {
        return None;
    }
    let file_path = match serde_json::from_value::<ReadOutput>(output.clone()).ok()? {
        ReadOutput::Text(text) => text.file_path,
        ReadOutput::FileUnchanged(unchanged) => unchanged.file_path,
        _ => return None,
    };
    let record = tool_input.as_object();
    let offset = record.and_then(|record| number_field(record, "offset"));
    let limit = record.and_then(|record| number_field(record, "limit"));
    let whole = |n: f64| (n.fract() == 0.0).then_some(n as i64);
    let key_offset = match offset {
        None => 1,
        Some(offset) => whole(offset)?,
    };
    let key_limit = match limit {
        None => None,
        Some(limit) => Some(whole(limit)?),
    };
    let key = create_read_file_state_key(
        &file_path,
        Some(key_offset),
        key_limit,
        ToolPathPlatform::Posix,
    );
    create_read_file_state_metadata_from_entry(
        completed_at_ms,
        read_file_state.and_then(|state| state.get(&key)),
        PersistedReadFileStateTool::Read,
    )
}

/// `createReadFileStateMetadataFromEntry`: nothing without an entry, and nothing for an entry
/// without its modification time, size or revision (the resume stale guard needs all three).
pub fn create_read_file_state_metadata_from_entry(
    completed_at_ms: i64,
    entry: Option<&ReadFileStateEntry>,
    tool: PersistedReadFileStateTool,
) -> Option<PersistedReadFileStateMetadata> {
    let entry = entry?;
    let (Some(mtime_ms), Some(size_bytes)) = (entry.mtime_ms, entry.size_bytes) else {
        return None;
    };
    let revision_id = entry
        .revision_id
        .clone()
        .filter(|revision| !revision.is_empty())?;
    Some(PersistedReadFileStateMetadata {
        tool,
        path: entry.path.clone(),
        content: entry.content.clone(),
        offset: entry.offset.map(|offset| offset as f64),
        limit: entry.limit.map(|limit| limit as f64),
        is_partial_view: entry.is_partial_view,
        read_at_ms: completed_at_ms as f64,
        revision_id,
        mtime_ms,
        size_bytes: size_bytes as f64,
    })
}

/// `parseReadFileStateMetadata`: the `readFileState` record of a part's metadata, when it is a
/// whole version-1 record of a persisted tool.
pub fn parse_read_file_state_metadata(metadata: &Value) -> Option<PersistedReadFileStateMetadata> {
    let read_state = metadata.as_object()?.get("readFileState")?.as_object()?;
    if read_state.get("schemaVersion").and_then(Value::as_f64)
        != Some(READ_FILE_STATE_METADATA_SCHEMA_VERSION as f64)
    {
        return None;
    }
    let tool = PersistedReadFileStateTool::parse(string_field(read_state, "tool")?)?;
    let path = string_field(read_state, "path").filter(|path| !path.is_empty())?;
    let content = string_field(read_state, "content")?;
    let read_at_ms = number_field(read_state, "readAtMs")?;
    let is_partial_view = read_state.get("isPartialView")?.as_bool()?;
    let revision_id =
        string_field(read_state, "revisionId").filter(|revision| !revision.is_empty())?;
    let mtime_ms = number_field(read_state, "mtimeMs")?;
    let size_bytes = number_field(read_state, "sizeBytes")?;
    Some(PersistedReadFileStateMetadata {
        tool,
        path: path.to_string(),
        content: content.to_string(),
        offset: number_field(read_state, "offset"),
        limit: number_field(read_state, "limit"),
        is_partial_view,
        read_at_ms,
        revision_id: revision_id.to_string(),
        mtime_ms,
        size_bytes,
    })
}

fn string_field<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    record.get(key)?.as_str()
}

/// `numberField`: a finite number.
fn number_field(record: &Map<String, Value>, key: &str) -> Option<f64> {
    record
        .get(key)?
        .as_f64()
        .filter(|number| number.is_finite())
}
