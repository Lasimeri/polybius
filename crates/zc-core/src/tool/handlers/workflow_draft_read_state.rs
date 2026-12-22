//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-draft-read-state.ts`
//! (69 lines): `recordAuthoredWorkflowDraft`, which records a draft a workflow tool just wrote
//! in the read-file state, so a following `Edit` of that draft needs no `Read` first.
//!
//! Differences: the port call is synchronous; `new Date()` is epoch milliseconds;
//! `Buffer.byteLength(source, "utf8")` is the UTF-8 length. The entry's `sourceTool` is the
//! authoring tool, named by `ReadFileStateTool` (crate::tool::types).

/// `WorkflowDraftAuthoringTool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowDraftAuthoringTool {
    CreateWorkflow,
    AmendWorkflow,
    FillWorkflowHole,
}

/// `CRLF_PATTERN`.
const CRLF_PATTERN: &str = r"\r\n";
/// `LF`.
const LF: &str = "\n";

/// The draft argument of `recordAuthoredWorkflowDraft`.
pub struct AuthoredWorkflowDraft<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub tool_name: WorkflowDraftAuthoringTool,
}

mod record {
    use std::sync::OnceLock;

    use zc_contracts::interfaces::file_system_port::{
        FileSystemOperationOptions, FileSystemStatRequest,
    };
    use zc_regex::JsRegex;

    use super::*;
    use crate::tool::path_normalization::ToolPathPlatform;
    use crate::tool::read_file_state::{
        create_read_file_state_key, normalize_read_file_state_mtime_ms,
    };
    use crate::tool::read_file_state_metadata::{
        PersistedReadFileStateTool, create_read_file_state_metadata_from_entry,
    };
    use crate::tool::types::{ReadFileStateEntry, ReadFileStateTool, ToolExecutionContext};

    fn now_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or_default()
    }

    /// `recordAuthoredWorkflowDraft(context, draft)`.
    pub fn record_authored_workflow_draft(
        context: &ToolExecutionContext,
        draft: &AuthoredWorkflowDraft<'_>,
    ) {
        static CRLF: OnceLock<JsRegex> = OnceLock::new();
        let (Some(read_file_state), Some(file_system_port)) = (
            context.read_file_state.as_ref(),
            context.file_system_port.as_ref(),
        ) else {
            return;
        };

        let revision = match file_system_port.stat(
            &FileSystemStatRequest {
                path: draft.path.to_string(),
                trace: context.trace_context.clone(),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        ) {
            Ok(info) => info.revision,
            Err(_) => return,
        };
        let Some(revision) = revision else {
            return;
        };

        let (source_tool, persisted_tool) = match draft.tool_name {
            WorkflowDraftAuthoringTool::CreateWorkflow => (
                ReadFileStateTool::CreateWorkflow,
                PersistedReadFileStateTool::CreateWorkflow,
            ),
            WorkflowDraftAuthoringTool::AmendWorkflow => (
                ReadFileStateTool::AmendWorkflow,
                PersistedReadFileStateTool::AmendWorkflow,
            ),
            WorkflowDraftAuthoringTool::FillWorkflowHole => (
                ReadFileStateTool::FillWorkflowHole,
                PersistedReadFileStateTool::FillWorkflowHole,
            ),
        };
        let entry = ReadFileStateEntry {
            path: draft.path.to_string(),
            content: CRLF
                .get_or_init(|| JsRegex::new(CRLF_PATTERN, "gu").expect("a valid expression"))
                .replace_all(draft.source, LF),
            offset: None,
            limit: None,
            is_partial_view: false,
            read_at: now_ms(),
            source_tool: Some(source_tool),
            revision_id: Some(revision.id.clone()),
            mtime_ms: normalize_read_file_state_mtime_ms(revision.mtime_ms),
            size_bytes: Some(revision.size_bytes.unwrap_or(draft.source.len() as i64)),
        };
        read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .set(
                create_read_file_state_key(draft.path, Some(1), None, ToolPathPlatform::Posix),
                entry.clone(),
            );

        let metadata =
            create_read_file_state_metadata_from_entry(entry.read_at, Some(&entry), persisted_tool);
        if let (Some(metadata), Some(record)) =
            (metadata, context.record_read_file_state_metadata.as_ref())
        {
            record(metadata);
        }
    }
}
pub use record::*;
