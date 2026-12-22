//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/edit.ts`: the Edit tool (entry,
//! handler, model content).
//!
//! Edit replaces `old_string` with `new_string` in a file the model has read and that has not
//! changed since: exactly, or through the looser matchers of `edit_matchers` (quotes, line-number
//! prefixes, escapes, trimmed lines, indentation, block anchors), once or everywhere
//! (`replace_all`); an empty `old_string` creates a file that does not exist or is empty. Expected
//! failures are handler failures (`{ result: false, errorCode, message }`), which the model reads
//! as `<tool_use_error>message</tool_use_error>`. The written content is recorded as read, and the
//! output carries the structured patch the tool row draws.
//!
//! Not carried: `stampMemoryOriginSessionId` (memory files under the session's memory root,
//! which the chat screen does not set), the execution telemetry (a non-enumerable `perf` that no
//! model text or display reads). The edited file's read-file state goes to the context's
//! `record_read_file_state_metadata` (none: nothing is recorded).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemLineEndings, FileSystemOperationOptions, FileSystemPortError,
    FileSystemReadTextRequest, FileSystemReadTextResult, FileSystemRevision, FileSystemStatRequest,
    FileSystemStatResult, FileSystemWriteTextRequest,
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
use zc_contracts::tools::edit::{
    DiffHunk, EditErrorCode, EditInput, EditOutput, edit_input_json_schema, edit_input_schema,
    edit_output_json_schema, edit_output_schema,
};

use crate::tool::diff::create_structured_patch;
use crate::tool::edit_matchers::{
    EditMatchResult, EditMatchStrategy, find_edit_match, normalize_line_endings,
    normalize_replacement_for_match, preserve_quote_style,
};
use crate::tool::handlers::read::{create_read_trace, find_similar_filename};
use crate::tool::handlers::write::record_read_file_state_metadata;
use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_workspace_path,
};
use crate::tool::read_file_state::{
    create_read_file_state_key, find_editable_read_file_state, normalize_read_file_state_mtime_ms,
};
use crate::tool::read_file_state_metadata::PersistedReadFileStateTool;
use crate::tool::types::{
    ReadFileStateEntry, ReadFileStateMap, ReadFileStateTool, ToolEntry, ToolError,
    ToolExecutionContext, ToolHandlerFailure, ToolMetadata,
};

const NON_UNIQUE_OLD_STRING_MESSAGE: &str = "old_string is not unique in the file. Provide more surrounding context or set replace_all to true.";
const MAX_EDIT_FILE_SIZE_BYTES: i64 = 1024 * 1024 * 1024;
const EDIT_NOT_READ_MESSAGE: &str =
    "File has not been read yet. Read it first before writing to it.";
const EDIT_STALE_MESSAGE: &str = "File has been modified since read, either by the user or by a linter. Read it again before attempting to write it.";
const EDIT_FRESHNESS_SUFFIX: &str =
    " (file state is current in your context \u{2014} no need to Read it back)";
const EDIT_CANCELLED_MESSAGE: &str = "Edit was cancelled before the file operation completed";

/// The provider description of Edit.
pub fn edit_provider_description() -> String {
    [
        "Performs exact string replacement in a file.",
        "",
        "- You must Read the file in this conversation before editing, or the call will fail.",
        "- `old_string` must match the file exactly, including indentation, and be unique \u{2014} the edit fails otherwise. Strip the Read line prefix (line number + tab) before matching.",
        "- `replace_all: true` replaces every occurrence instead.",
    ]
    .join("\n")
}

/// The text the model reads after an edit.
pub fn format_edit_model_content(output: &Value) -> ModelMessageContent {
    let record = output.as_object();
    let file_path = record
        .and_then(|record| record.get("filePath"))
        .and_then(Value::as_str)
        .unwrap_or("the file");
    let flag = |key: &str| record.and_then(|record| record.get(key)) == Some(&Value::Bool(true));
    let user_modified = flag("userModified");
    let modified_note = if user_modified {
        ".  The user modified your proposed changes before accepting them. "
    } else {
        ""
    };
    let freshness_suffix = if user_modified {
        ""
    } else {
        EDIT_FRESHNESS_SUFFIX
    };
    ModelMessageContent::Text(if flag("replaceAll") {
        format!(
            "The file {file_path} has been updated{modified_note}. All occurrences were successfully replaced.{freshness_suffix}"
        )
    } else {
        format!(
            "The file {file_path} has been updated successfully{modified_note}.{freshness_suffix}"
        )
    })
}

/// The Edit handler.
pub fn edit_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let EditInput {
        file_path,
        old_string,
        new_string,
        replace_all,
    } = parse_edit_input(input)?;
    if context.file_system_port.is_none() {
        return Err(not_configured(context));
    }
    if old_string == new_string {
        return edit_failure(
            EditErrorCode::NoChange,
            "No changes to make: old_string and new_string are exactly the same.",
        );
    }
    if file_path.is_empty() {
        // The shared path policy would throw a plain error for an empty path and lose Edit's own
        // code + message failure (the model would miss the tool_use_error envelope).
        return edit_failure(EditErrorCode::InvalidPath, "Tool path must not be empty");
    }
    let path = resolve_workspace_path(ToolWorkspacePathOptions {
        input_path: &file_path,
        operation: ToolPathOperation::Write,
        working_directory: &context.working_directory,
        workspace_root: &context.workspace_root,
    })?;

    let Some(stat) = stat_editable_file(&path, context)? else {
        if old_string.is_empty() {
            return write_edit_result(
                context,
                EditWrite {
                    file_path: &path,
                    input_file_path: &file_path,
                    original_file: String::new(),
                    actual_old_string: String::new(),
                    actual_new_string: new_string.clone(),
                    new_content: new_string,
                    read: None,
                    replace_all,
                    match_strategy: None,
                    match_candidate_count: None,
                },
            );
        }
        let suggestion = find_similar_filename(&path, context);
        return edit_failure(
            EditErrorCode::FileNotExist,
            &format!(
                "File does not exist. Note: your current working directory is {}.{}",
                context.working_directory,
                suggestion.map_or_else(String::new, |name| format!(" Did you mean {name}?"))
            ),
        );
    };
    if stat.size_bytes > MAX_EDIT_FILE_SIZE_BYTES {
        return edit_failure(
            EditErrorCode::FileTooLarge,
            "File is too large to edit (1GB). Maximum editable file size is 1GB.",
        );
    }

    let read = context
        .file_system_port
        .as_ref()
        .ok_or_else(|| not_configured(context))?
        .read_text_file(
            &FileSystemReadTextRequest {
                path: path.clone(),
                encoding: None,
                max_bytes: None,
                trace: Some(create_read_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failure)?;
    let content = normalize_line_endings(&read.content);
    let old_normalized = normalize_line_endings(&old_string);
    let requested_new_string = normalize_line_endings(&new_string);

    if old_string.is_empty() {
        if !js_trim(&content).is_empty() {
            return edit_failure(
                EditErrorCode::FileExistsNoOldString,
                "Cannot create new file - file already exists.",
            );
        }
        if let Some(failure) = editable_read_state_failure(&path, &read, context) {
            return failure;
        }
        return write_edit_result(
            context,
            EditWrite {
                file_path: &path,
                input_file_path: &file_path,
                original_file: content,
                actual_old_string: String::new(),
                actual_new_string: requested_new_string.clone(),
                new_content: requested_new_string,
                read: Some(&read),
                replace_all,
                match_strategy: None,
                match_candidate_count: None,
            },
        );
    }

    if path.ends_with(".ipynb") {
        return edit_failure(
            EditErrorCode::NotebookFile,
            "File is a Jupyter Notebook. Use the NotebookEdit to edit this file.",
        );
    }
    if let Some(failure) = editable_read_state_failure(&path, &read, context) {
        return failure;
    }

    let (actual_old_string, strategy, candidate_count) =
        match find_edit_match(&content, &old_normalized, replace_all) {
            EditMatchResult::NotFound => {
                return edit_failure(
                    EditErrorCode::OldStringNotFound,
                    &format!("String to replace not found in file.\nString: {old_string}"),
                );
            }
            EditMatchResult::Ambiguous {
                candidate_count, ..
            } => {
                return edit_failure(
                    EditErrorCode::AmbiguousReplace,
                    &create_ambiguous_edit_message(candidate_count, &old_string),
                );
            }
            EditMatchResult::Matched {
                actual_string,
                strategy,
                candidate_count,
            } => (actual_string, strategy, candidate_count),
        };
    let match_count = count_occurrences(&content, &actual_old_string);
    if !replace_all && match_count > 1 {
        return edit_failure(
            EditErrorCode::AmbiguousReplace,
            &create_ambiguous_edit_message(match_count, &old_string),
        );
    }
    let normalized_new_string = normalize_replacement_for_match(strategy, &requested_new_string);
    let actual_new_string =
        preserve_quote_style(&old_normalized, &actual_old_string, &normalized_new_string);
    let new_content = apply_edit_to_content(
        &content,
        &actual_old_string,
        &actual_new_string,
        replace_all,
    );
    write_edit_result(
        context,
        EditWrite {
            file_path: &path,
            input_file_path: &file_path,
            original_file: content,
            actual_old_string,
            actual_new_string,
            new_content,
            read: Some(&read),
            replace_all,
            match_strategy: Some(strategy),
            match_candidate_count: Some(candidate_count),
        },
    )
}

/// The Edit entry.
pub fn edit_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Replace exact text in a file through the file-system adapter".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: edit_input_json_schema(),
            output_schema: edit_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "edit".to_string(),
                reason: "Edit modifies file contents through the file-system adapter".to_string(),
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
                user_visible_message: EDIT_CANCELLED_MESSAGE.to_string(),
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
            name: "Edit".to_string(),
            description: Some(edit_provider_description()),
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
        handler: Arc::new(edit_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_edit_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(edit_input_schema()),
        runtime_output_schema: Some(edit_output_schema()),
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

/// An expected failure, as the handler's output.
fn edit_failure(error_code: EditErrorCode, message: &str) -> Result<Value, ToolError> {
    serde_json::to_value(ToolHandlerFailure {
        result: false,
        error_code: error_code.as_i64(),
        message: message.to_string(),
    })
    .map_err(|error| tool_failed(format!("Edit failure could not be serialized: {error}")))
}

fn parse_edit_input(input: &Value) -> Result<EditInput, ToolError> {
    let parsed = zc_schema::zod3::parse(&edit_input_schema(), input)
        .map_err(|error| tool_failed(format!("Edit input is invalid: {error}")))?;
    serde_json::from_value(parsed)
        .map_err(|error| tool_failed(format!("Edit input is invalid: {error}")))
}

fn tool_failed(message: String) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn not_configured(context: &ToolExecutionContext) -> ToolError {
    let mut error_context = Map::new();
    error_context.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    error_context.insert("toolName".to_string(), Value::from("Edit"));
    Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        "FileSystemPort is not configured for Edit tool",
        Some(CreateCoreErrorOptions {
            context: Some(error_context),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// An adapter error, passed on as the TypeScript rethrows it; a cancelled operation is the
/// tool's cancellation.
fn file_system_failure(error: FileSystemPortError) -> ToolError {
    if error.code == FileSystemErrorCode::Cancelled {
        return Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            EDIT_CANCELLED_MESSAGE,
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

/// The file's stat, or `None` when it does not exist.
fn stat_editable_file(
    file_path: &str,
    context: &ToolExecutionContext,
) -> Result<Option<FileSystemStatResult>, ToolError> {
    let Some(port) = &context.file_system_port else {
        return Ok(None);
    };
    match port.stat(
        &FileSystemStatRequest {
            path: file_path.to_string(),
            trace: Some(create_read_trace(context)),
        },
        &FileSystemOperationOptions::default(),
        &context.cancel,
    ) {
        Ok(stat) => Ok(Some(stat)),
        Err(error) if error.code == FileSystemErrorCode::NotFound => Ok(None),
        Err(error) => Err(file_system_failure(error)),
    }
}

/// The read state an edit needs: a full read that is still current. Without a read-file state
/// there is nothing to check.
fn editable_read_state_failure(
    file_path: &str,
    current_read: &FileSystemReadTextResult,
    context: &ToolExecutionContext,
) -> Option<Result<Value, ToolError>> {
    let state = context
        .read_file_state
        .as_ref()?
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let last_read = find_editable_read_file_state(Some(&state), file_path, ToolPathPlatform::Posix);
    let Some(last_read) = last_read.filter(|entry| !entry.is_partial_view) else {
        return Some(edit_failure(
            EditErrorCode::FileNotRead,
            EDIT_NOT_READ_MESSAGE,
        ));
    };
    if !has_read_state_changed(last_read, current_read) {
        return None;
    }
    if is_strict_full_read(last_read) && last_read.content == current_read.content {
        return None;
    }
    Some(edit_failure(EditErrorCode::StaleFile, EDIT_STALE_MESSAGE))
}

fn is_strict_full_read(entry: &ReadFileStateEntry) -> bool {
    if entry.is_partial_view {
        return false;
    }
    entry.offset.unwrap_or(1) <= 1 && entry.limit.is_none()
}

fn has_read_state_changed(
    last_read: &ReadFileStateEntry,
    current_read: &FileSystemReadTextResult,
) -> bool {
    let current_mtime_ms = current_read
        .revision
        .as_ref()
        .and_then(|revision| revision.mtime_ms);
    if let (Some(last_mtime), Some(current_mtime)) = (last_read.mtime_ms, current_mtime_ms) {
        // Sub-millisecond precision: stale only when the current whole millisecond is later
        // than the read's, or the size changed.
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
    let current_revision_id = current_read
        .revision
        .as_ref()
        .map(|revision| revision.id.as_str());
    matches!(
        (last_read.revision_id.as_deref(), current_revision_id),
        (Some(last), Some(current)) if !last.is_empty() && !current.is_empty() && last != current
    )
}

/// What [`write_edit_result`] writes.
struct EditWrite<'a> {
    file_path: &'a str,
    input_file_path: &'a str,
    original_file: String,
    actual_old_string: String,
    actual_new_string: String,
    new_content: String,
    read: Option<&'a FileSystemReadTextResult>,
    replace_all: bool,
    match_strategy: Option<EditMatchStrategy>,
    match_candidate_count: Option<usize>,
}

/// Writes the edited content (the file's encoding, line endings and revision kept), records it
/// as read, and builds the output with the structured patch.
fn write_edit_result(
    context: &ToolExecutionContext,
    edit: EditWrite<'_>,
) -> Result<Value, ToolError> {
    let port = context
        .file_system_port
        .as_ref()
        .ok_or_else(|| not_configured(context))?;
    let write_result = port
        .write_text_file(
            &FileSystemWriteTextRequest {
                path: edit.file_path.to_string(),
                content: edit.new_content.clone(),
                encoding: edit.read.map(|read| read.encoding),
                line_endings: Some(
                    edit.read
                        .and_then(|read| read.line_endings)
                        .unwrap_or_else(|| detect_line_endings(&edit.original_file)),
                ),
                create_parents: Some(true),
                atomic: Some(true),
                expected_revision: edit.read.and_then(|read| read.revision.clone()),
                trace: Some(create_read_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failure)?;
    let entry = context.read_file_state.as_ref().map(|state| {
        update_read_file_state_after_edit(
            &mut state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            edit.file_path,
            &edit.new_content,
            write_result.revision.as_ref(),
        )
    });
    record_read_file_state_metadata(context, entry.as_ref(), PersistedReadFileStateTool::Edit);
    let structured_patch: Vec<DiffHunk> =
        create_structured_patch(edit.input_file_path, &edit.new_content, &edit.original_file)
            .into_iter()
            .map(|hunk| DiffHunk {
                old_start: hunk.old_start,
                old_lines: hunk.old_lines,
                new_start: hunk.new_start,
                new_lines: hunk.new_lines,
                lines: hunk.lines,
            })
            .collect();
    let output = EditOutput {
        file_path: edit.input_file_path.to_string(),
        old_string: edit.actual_old_string,
        new_string: edit.actual_new_string,
        original_file: edit.original_file,
        structured_patch,
        user_modified: false,
        replace_all: edit.replace_all,
        match_strategy: edit
            .match_strategy
            .map(|strategy| strategy.as_str().to_string()),
        match_candidate_count: edit.match_candidate_count.map(|count| count as i64),
        git_diff: None,
        perf: None,
    };
    serde_json::to_value(output)
        .map_err(|error| tool_failed(format!("Edit output could not be serialized: {error}")))
}

fn update_read_file_state_after_edit(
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
        source_tool: Some(ReadFileStateTool::Edit),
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

/// Non-overlapping occurrences of `needle` (`indexOf` from the end of the previous one).
fn count_occurrences(content: &str, needle: &str) -> usize {
    if needle.is_empty() {
        // Not reached: a match is never empty. (The TypeScript loop would not advance on an
        // empty needle.)
        return 0;
    }
    content.matches(needle).count()
}

/// `content` with `new_string` in place of `old_string`; an empty replacement of a line without
/// its newline also takes the newline after it.
fn apply_edit_to_content(
    content: &str,
    old_string: &str,
    new_string: &str,
    replace_all: bool,
) -> String {
    if !new_string.is_empty() {
        return replace_literal(content, old_string, new_string, replace_all);
    }
    let with_newline = format!("{old_string}\n");
    let search = if !old_string.ends_with('\n') && content.contains(&with_newline) {
        with_newline.as_str()
    } else {
        old_string
    };
    replace_literal(content, search, new_string, replace_all)
}

/// A literal replacement (the TypeScript passes a function so that `$&` and `$$` stay text).
fn replace_literal(content: &str, search: &str, replacement: &str, replace_all: bool) -> String {
    if replace_all {
        content.replace(search, replacement)
    } else {
        content.replacen(search, replacement, 1)
    }
}

fn create_ambiguous_edit_message(match_count: usize, old_string: &str) -> String {
    if match_count > 0 {
        return format!(
            "Found {match_count} matches of the string to replace, but replace_all is false. To replace all occurrences, set replace_all to true. To replace only one occurrence, please provide more context to uniquely identify the instance.\nString: {old_string}"
        );
    }
    NON_UNIQUE_OLD_STRING_MESSAGE.to_string()
}

/// The dominant line ending of `content`.
fn detect_line_endings(content: &str) -> FileSystemLineEndings {
    let bytes = content.as_bytes();
    let (mut crlf_count, mut lf_count) = (0usize, 0usize);
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'\n' {
            continue;
        }
        if index > 0 && bytes[index - 1] == b'\r' {
            crlf_count += 1;
        } else {
            lf_count += 1;
        }
    }
    if crlf_count > lf_count {
        FileSystemLineEndings::Crlf
    } else {
        FileSystemLineEndings::Lf
    }
}

/// `String.prototype.trim` (JavaScript white space).
fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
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
        // lanes/t3/file_tools_probe.ts, E2 and E5.
        assert_eq!(
            format_edit_model_content(&json!({"filePath": "/w/e.txt", "replaceAll": false})),
            ModelMessageContent::Text("The file /w/e.txt has been updated successfully. (file state is current in your context \u{2014} no need to Read it back)".to_string())
        );
        assert_eq!(
            format_edit_model_content(&json!({"filePath": "/w/e.txt", "replaceAll": true})),
            ModelMessageContent::Text("The file /w/e.txt has been updated. All occurrences were successfully replaced. (file state is current in your context \u{2014} no need to Read it back)".to_string())
        );
    }

    #[test]
    fn replacements_are_literal_and_a_removed_line_takes_its_newline() {
        // E10 and E16 of the probe.
        assert_eq!(
            apply_edit_to_content("keep\ndrop\nkeep2\n", "drop", "", false),
            "keep\nkeep2\n"
        );
        assert_eq!(
            apply_edit_to_content("x = 2\nx = 2\n", "x = 2\nx = 2", "$& and $$", false),
            "$& and $$\n"
        );
        assert_eq!(apply_edit_to_content("a a a", "a", "b", true), "b b b");
        assert_eq!(apply_edit_to_content("a a a", "a", "b", false), "b a a");
        assert_eq!(count_occurrences("aaaa", "aa"), 2);
        assert_eq!(
            detect_line_endings("a\r\nb\r\nc\n"),
            FileSystemLineEndings::Crlf
        );
        assert_eq!(detect_line_endings(""), FileSystemLineEndings::Lf);
    }
}
