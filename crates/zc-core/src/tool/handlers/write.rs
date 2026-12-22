//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/write.ts`: the Write tool (entry,
//! handler, model content).
//!
//! Write creates a file or replaces one the model has read in full and that has not changed
//! since (the read-file state), through the file-system adapter (atomic, parents created, the
//! file's encoding, line endings and revision kept), records the written content as read, and
//! answers with the structured patch against the old content.
//!
//! Not carried: `stampMemoryOriginSessionId` (it changes a memory file's frontmatter, and only
//! under the session's memory root, which the chat screen does not set: content is written as
//! given), the execution telemetry (`attachToolExecutionTelemetry` adds a non-enumerable `perf`
//! that no model text or display reads). The written file's read-file state goes to the
//! context's `record_read_file_state_metadata` (none: nothing is recorded, as in the
//! TypeScript).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemPortError,
    FileSystemReadTextRequest, FileSystemReadTextResult, FileSystemRevision,
    FileSystemWriteTextRequest,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::write::{
    WriteInput, WriteOutput, WriteOutputType, write_input_json_schema, write_input_schema,
    write_output_json_schema, write_output_schema,
};

use crate::tool::diff::create_structured_patch;
use crate::tool::handlers::read::create_read_trace;
use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_workspace_path,
};
use crate::tool::read_file_state::{
    create_read_file_state_key, find_latest_read_file_state, normalize_read_file_state_mtime_ms,
};
use crate::tool::read_file_state_metadata::{
    PersistedReadFileStateTool, create_read_file_state_metadata_from_entry,
};
use crate::tool::types::{
    ReadFileStateEntry, ReadFileStateMap, ReadFileStateTool, ToolEntry, ToolError,
    ToolExecutionContext, ToolMetadata,
};

const WRITE_STORAGE_SUFFIX: &str =
    " (file state is current in your context \u{2014} no need to Read it back)";
const WRITE_USER_MODIFIED_NOTE: &str =
    " The user modified your proposed content before accepting it.";
const WRITE_NOT_READ_MESSAGE: &str =
    "File has not been read yet. Read it first before writing to it.";
const WRITE_STALE_MESSAGE: &str = "File has been modified since read, either by the user or by a linter. Read it again before attempting to write it.";
const WRITE_CANCELLED_MESSAGE: &str = "Write was cancelled before the file operation completed";

/// The provider description of Write.
pub fn write_provider_description() -> String {
    [
        "Writes a file to the local filesystem, overwriting if one exists.",
        "",
        "When to use: creating a new file, or fully replacing one you've already Read. Overwriting an existing file you haven't Read will fail. For partial changes, use Edit instead.",
    ]
    .join("\n")
}

/// The text the model reads after a write.
pub fn format_write_model_content(output: &Value) -> ModelMessageContent {
    let Some(record) = output.as_object() else {
        return ModelMessageContent::Text("The file has been written successfully.".to_string());
    };
    let file_path = record
        .get("filePath")
        .and_then(Value::as_str)
        .unwrap_or("the file");
    let user_modified = record.get("userModified") == Some(&Value::Bool(true));
    let user_modified_note = if user_modified {
        WRITE_USER_MODIFIED_NOTE
    } else {
        ""
    };
    let storage_suffix_note = if user_modified {
        ""
    } else {
        WRITE_STORAGE_SUFFIX
    };
    ModelMessageContent::Text(
        if record.get("type").and_then(Value::as_str) == Some("create") {
            format!(
                "File created successfully at: {file_path}{user_modified_note}{storage_suffix_note}"
            )
        } else {
            format!(
                "The file {file_path} has been updated successfully.{user_modified_note}{storage_suffix_note}"
            )
        },
    )
}

/// The Write handler.
pub fn write_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let WriteInput { file_path, content } = parse_write_input(input)?;
    let Some(file_system_port) = context.file_system_port.clone() else {
        let mut error_context = Map::new();
        error_context.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.clone()),
        );
        error_context.insert("toolName".to_string(), Value::from("Write"));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "FileSystemPort is not configured for Write tool",
            Some(CreateCoreErrorOptions {
                context: Some(error_context),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let path = resolve_workspace_path(ToolWorkspacePathOptions {
        input_path: &file_path,
        operation: ToolPathOperation::Write,
        working_directory: &context.working_directory,
        workspace_root: &context.workspace_root,
    })?;

    let mut original: Option<FileSystemReadTextResult> = None;
    match file_system_port.read_text_file(
        &FileSystemReadTextRequest {
            path: path.clone(),
            encoding: None,
            max_bytes: None,
            trace: Some(create_read_trace(context)),
        },
        &FileSystemOperationOptions::default(),
        &context.cancel,
    ) {
        Ok(read) => {
            {
                let state = context.read_file_state.as_ref().map(|state| {
                    state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                });
                assert_writable_existing_file_is_fresh(&path, &read, state.as_deref())?;
            }
            original = Some(read);
        }
        Err(error) if error.code == FileSystemErrorCode::NotFound => {}
        Err(error) => return Err(file_system_failure(error)),
    }

    let write_result = file_system_port
        .write_text_file(
            &FileSystemWriteTextRequest {
                path: path.clone(),
                content: content.clone(),
                encoding: original.as_ref().map(|read| read.encoding),
                line_endings: original.as_ref().and_then(|read| read.line_endings),
                create_parents: Some(true),
                atomic: Some(true),
                expected_revision: original.as_ref().and_then(|read| read.revision.clone()),
                trace: Some(create_read_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failure)?;

    let entry = context.read_file_state.as_ref().map(|state| {
        update_read_file_state_after_write(
            &mut state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            &path,
            &content,
            write_result.revision.as_ref(),
        )
    });
    record_read_file_state_metadata(context, entry.as_ref(), PersistedReadFileStateTool::Write);

    // An existing empty file counts as created, as `if (originalFile)` does.
    let output = match original
        .map(|read| read.content)
        .filter(|old| !old.is_empty())
    {
        Some(original_file) => WriteOutput {
            type_: WriteOutputType::Update,
            structured_patch: create_structured_patch(&file_path, &content, &original_file),
            file_path,
            content,
            original_file: Some(original_file),
            git_diff: None,
            user_modified: Some(false),
            perf: None,
        },
        None => WriteOutput {
            type_: WriteOutputType::Create,
            file_path,
            content,
            structured_patch: Vec::new(),
            original_file: None,
            git_diff: None,
            user_modified: Some(false),
            perf: None,
        },
    };
    serde_json::to_value(output).map_err(|error| {
        tool_failed(
            format!("Write output could not be serialized: {error}"),
            Map::new(),
        )
    })
}

/// The Write entry.
pub fn write_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Create or overwrite a file through the file-system adapter".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: write_input_json_schema(),
            output_schema: write_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "edit".to_string(),
                reason: "Write creates or overwrites files through the file-system adapter"
                    .to_string(),
                risk_level: RiskLevel::Medium,
                side_effect_scope: ToolSideEffectScope::Workspace,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::Path],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::Path]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: 1_000_000,
                max_model_bytes: 100_000,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(100_000),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: Some(30_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: WRITE_CANCELLED_MESSAGE.to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: "Write".to_string(),
            description: Some(write_provider_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(1_000_000),
            side_effect_scope: ToolSideEffectScope::Workspace,
            risk_level: RiskLevel::Medium,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(write_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_write_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(write_input_schema()),
        runtime_output_schema: Some(write_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

fn parse_write_input(input: &Value) -> Result<WriteInput, ToolError> {
    let parsed = zc_schema::zod3::parse(&write_input_schema(), input)
        .map_err(|error| tool_failed(format!("Write input is invalid: {error}"), Map::new()))?;
    serde_json::from_value(parsed)
        .map_err(|error| tool_failed(format!("Write input is invalid: {error}"), Map::new()))
}

fn tool_failed(message: String, context: Map<String, Value>) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn coded_failure(message: &str, code: &str, file_path: &str) -> ToolError {
    let mut context = Map::new();
    context.insert("code".to_string(), Value::from(code));
    context.insert("filePath".to_string(), Value::from(file_path));
    tool_failed(message.to_string(), context)
}

/// An adapter error, passed on as the TypeScript rethrows it: its message reaches the model; a
/// cancelled operation is the tool's cancellation.
fn file_system_failure(error: FileSystemPortError) -> ToolError {
    if error.code == FileSystemErrorCode::Cancelled {
        return Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            WRITE_CANCELLED_MESSAGE,
            None,
        ));
    }
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &error.message.clone(),
        Some(CreateCoreErrorOptions {
            cause: Some(Arc::new(error)),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// An existing file may be replaced only after a full read that is still current.
fn assert_writable_existing_file_is_fresh(
    file_path: &str,
    current_read: &FileSystemReadTextResult,
    read_file_state: Option<&ReadFileStateMap>,
) -> Result<(), ToolError> {
    let last_read =
        find_latest_read_file_state(read_file_state, file_path, ToolPathPlatform::Posix);
    let Some(last_read) = last_read.filter(|entry| !entry.is_partial_view) else {
        return Err(coded_failure(
            WRITE_NOT_READ_MESSAGE,
            "write_file_not_read",
            file_path,
        ));
    };
    if !has_read_state_changed(last_read, current_read) {
        return Ok(());
    }
    if is_strict_full_read(last_read) && last_read.content == current_read.content {
        return Ok(());
    }
    Err(coded_failure(
        WRITE_STALE_MESSAGE,
        "write_file_stale",
        file_path,
    ))
}

fn has_read_state_changed(
    last_read: &ReadFileStateEntry,
    current_read: &FileSystemReadTextResult,
) -> bool {
    let current_revision_id = current_read
        .revision
        .as_ref()
        .map(|revision| revision.id.as_str());
    if let (Some(last), Some(current)) = (last_read.revision_id.as_deref(), current_revision_id)
        && !last.is_empty()
        && !current.is_empty()
        && last != current
    {
        return true;
    }
    let current_mtime_ms = current_read
        .revision
        .as_ref()
        .and_then(|revision| revision.mtime_ms);
    if let (Some(last_mtime), Some(current_mtime)) = (last_read.mtime_ms, current_mtime_ms) {
        // Whole milliseconds on both sides: a sub-millisecond difference must not make a write
        // whose content is known to be unchanged stale.
        let mtime_advanced = match (
            normalize_read_file_state_mtime_ms(Some(current_mtime)),
            normalize_read_file_state_mtime_ms(Some(last_mtime)),
        ) {
            (Some(current), Some(last)) => current > last,
            _ => false,
        };
        return mtime_advanced || last_read.size_bytes != Some(current_read.size_bytes);
    }
    if let Some(size) = last_read.size_bytes
        && size != current_read.size_bytes
    {
        return true;
    }
    is_strict_full_read(last_read) && last_read.content != current_read.content
}

fn is_strict_full_read(entry: &ReadFileStateEntry) -> bool {
    if entry.is_partial_view {
        return false;
    }
    entry.offset.unwrap_or(1) <= 1 && entry.limit.is_none()
}

fn update_read_file_state_after_write(
    read_file_state: &mut ReadFileStateMap,
    file_path: &str,
    content: &str,
    revision: Option<&FileSystemRevision>,
) -> ReadFileStateEntry {
    let entry = ReadFileStateEntry {
        path: file_path.to_string(),
        content: content.to_string(),
        offset: None,
        limit: None,
        is_partial_view: false,
        read_at: now_ms(),
        source_tool: Some(ReadFileStateTool::Write),
        revision_id: revision.map(|revision| revision.id.clone()),
        mtime_ms: normalize_read_file_state_mtime_ms(
            revision.and_then(|revision| revision.mtime_ms),
        ),
        size_bytes: Some(
            revision
                .and_then(|revision| revision.size_bytes)
                .unwrap_or(content.len() as i64),
        ),
    };
    read_file_state.set(
        create_read_file_state_key(file_path, Some(1), None, ToolPathPlatform::Posix),
        entry.clone(),
    );
    entry
}

/// `recordReadFileStateMetadata` of write.ts and edit.ts: the entry the write left, completed
/// at its `readAt` (`createReadFileStateMetadataFromEntry`).
pub(crate) fn record_read_file_state_metadata(
    context: &ToolExecutionContext,
    entry: Option<&ReadFileStateEntry>,
    tool: PersistedReadFileStateTool,
) {
    let Some(record) = &context.record_read_file_state_metadata else {
        return;
    };
    let completed_at = entry.map_or_else(now_ms, |entry| entry.read_at);
    if let Some(metadata) = create_read_file_state_metadata_from_entry(completed_at, entry, tool) {
        record(metadata);
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_model_texts_are_the_originals() {
        // lanes/t3/file_tools_probe.ts, W1 and W2.
        assert_eq!(
            format_write_model_content(&json!({"type": "create", "filePath": "/w/a.txt"})),
            ModelMessageContent::Text("File created successfully at: /w/a.txt (file state is current in your context \u{2014} no need to Read it back)".to_string())
        );
        assert_eq!(
            format_write_model_content(&json!({"type": "update", "filePath": "/w/a.txt", "userModified": false})),
            ModelMessageContent::Text("The file /w/a.txt has been updated successfully. (file state is current in your context \u{2014} no need to Read it back)".to_string())
        );
        assert_eq!(
            format_write_model_content(&json!({"type": "update", "userModified": true})),
            ModelMessageContent::Text("The file the file has been updated successfully. The user modified your proposed content before accepting it.".to_string())
        );
        assert_eq!(
            format_write_model_content(&json!("x")),
            ModelMessageContent::Text("The file has been written successfully.".to_string())
        );
    }
}
