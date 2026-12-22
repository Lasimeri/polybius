//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read.ts`: the Read tool (entry,
//! handler, input checks, model content).
//!
//! Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`,
//! `read-video.ts`, `read-pdf.ts` and the image processor port). A path with an image or video
//! extension fails with a tool error that says so, instead of being read as text; PDF files are
//! read as text, which is what the TypeScript does for a model without PDF input. A finished
//! text or unchanged read hands its read-file state to the context's
//! `record_read_file_state_metadata` (none: nothing is recorded, as in the TypeScript).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemListDirectoryRequest, FileSystemNodeKind,
    FileSystemOperationOptions, FileSystemReadTextRangeResult, FileSystemRevision,
    FileSystemStatRequest, FileSystemStatResult,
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
use zc_contracts::tools::read::{
    READ_DEFAULT_MAX_LINES, READ_MAX_FILE_SIZE_BYTES, ReadInput, ReadOutput, ReadTextOutput,
    read_input_json_schema, read_input_schema, read_pdf_input_json_schema,
};
use zc_contracts::tools::read_pdf::get_read_pdf_pages_validation_failure;
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::handlers::read_text::{
    ReadTextError, ReadTextFileForModelOptions, format_read_text_output, read_text_file_for_model,
};
use crate::tool::path_normalization::{
    ToolPathPlatform, posix_basename, posix_dirname, posix_extname,
};
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_workspace_path,
};
use crate::tool::read_file_state::{
    create_read_file_state_key, normalize_read_file_state_mtime_ms,
};
use crate::tool::read_file_state_metadata::create_read_file_state_metadata;
use crate::tool::types::{
    ReadFileStateEntry, ReadFileStateMap, ReadFileStateTool, ToolEntry, ToolError,
    ToolExecutionContext, ToolExecutionModelContext, ToolHandlerFailure,
    ToolInputValidationContext, ToolInputValidationResult, ToolMetadata, ToolModelContract,
};

pub use crate::tool::handlers::read_text::add_read_line_numbers;

const FILE_UNCHANGED_STUB: &str = "Wasted call \u{2014} file unchanged since your last Read. Refer to that earlier tool_result instead.";
/// The timeout of a Read that renders PDF pages (`READ_PDF_TOOL_TIMEOUT_MS`: the render timeout
/// plus 30 seconds).
const READ_PDF_TOOL_TIMEOUT_MS: i64 = 120_000 + 30_000;
const READ_PROVIDER_PDF_DESCRIPTION_LINE: &str = "- Reads PDF files (.pdf). For large PDFs (more than 10 pages), provide the `pages` parameter to read specific page ranges (e.g. \"1-5\"). Maximum 20 pages per request.";

/// The provider description of Read.
pub fn read_provider_description() -> String {
    [
        "Reads a file from the local filesystem.".to_string(),
        String::new(),
        "- `file_path` must be an absolute path.".to_string(),
        format!("- Reads up to {READ_DEFAULT_MAX_LINES} lines by default."),
        "- You can optionally specify a line offset and limit (especially handy for long files), but it's recommended to read the whole file by not providing these parameters".to_string(),
        "- Results are returned using cat -n format, with line numbers starting at 1".to_string(),
        "- Reads images (PNG, JPG, \u{2026}) and presents them visually.".to_string(),
        "- Reads videos (MP4, MOV, WEBM, \u{2026}) and presents them as video input (subject to ZCode's video input limit).".to_string(),
        "- Reading a directory, a missing file, or an empty file returns an error or system reminder rather than content.".to_string(),
        "- Do NOT re-read a file you just edited to verify \u{2014} Edit/Write would have errored if the change failed, and the harness tracks file state for you.".to_string(),
    ]
    .join("\n")
}

/// The model content of a Read output (`formatReadModelContent`): an output that does not parse
/// as a Read output is its JSON text.
pub fn format_read_model_content(output: &Value) -> ModelMessageContent {
    match serde_json::from_value::<ReadOutput>(output.clone()) {
        Ok(parsed) => format_read_output(&parsed, output),
        Err(_) => ModelMessageContent::Text(stringify_read_output_fallback(output)),
    }
}

fn format_read_output(output: &ReadOutput, raw: &Value) -> ModelMessageContent {
    match output {
        ReadOutput::Text(text) => ModelMessageContent::Text(format_read_text_output(text)),
        ReadOutput::FileUnchanged(_) => ModelMessageContent::Text(FILE_UNCHANGED_STUB.to_string()),
        ReadOutput::Image(_)
        | ReadOutput::Video(_)
        | ReadOutput::Pdf(_)
        | ReadOutput::Parts(_)
        | ReadOutput::Notebook(_) => ModelMessageContent::Text(stringify_read_output_fallback(raw)),
    }
}

fn stringify_read_output_fallback(output: &Value) -> String {
    match output {
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    }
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

/// The Read handler.
pub fn read_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let ReadInput {
        file_path,
        offset,
        limit,
        pages: _,
    } = parse_read_input(input)?;
    let Some(file_system_port) = context.file_system_port.clone() else {
        let mut error_context = Map::new();
        error_context.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.clone()),
        );
        error_context.insert("toolName".to_string(), Value::from("Read"));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "FileSystemPort is not configured for Read tool",
            Some(CreateCoreErrorOptions {
                context: Some(error_context),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let file_path = resolve_workspace_path(ToolWorkspacePathOptions {
        input_path: &file_path,
        operation: ToolPathOperation::Read,
        working_directory: &context.working_directory,
        workspace_root: &context.workspace_root,
    })?;

    if let Some(kind) = unported_media_kind(&file_path) {
        let mut error_context = Map::new();
        error_context.insert("code".to_string(), Value::from("read_media_unavailable"));
        error_context.insert("filePath".to_string(), Value::from(file_path.clone()));
        return Err(tool_failed(
            format!("Reading {kind} files is not available in this build of ZCode."),
            error_context,
        ));
    }

    let trace = create_read_trace(context);
    let failure = |error: zc_contracts::interfaces::file_system_port::FileSystemPortError| {
        map_file_system_error(error, &file_path, context)
    };
    let stat = file_system_port
        .stat(
            &FileSystemStatRequest {
                path: file_path.clone(),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(failure)?;
    let cache_offset = normalize_cache_offset(offset);
    let cache_key = create_read_file_state_key(
        &file_path,
        Some(cache_offset),
        limit,
        ToolPathPlatform::Posix,
    );
    if let Some(state) = &context.read_file_state {
        let fresh = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&cache_key)
            .is_some_and(|cached| is_cached_read_fresh(cached, &stat));
        if fresh {
            let output = json!({ "type": "file_unchanged", "filePath": file_path });
            record_read_file_state_metadata(context, &output, input);
            return Ok(output);
        }
    }

    let mut range_read_revision: Option<FileSystemRevision> = None;
    let mut on_read = |read: &FileSystemReadTextRangeResult| {
        range_read_revision = read.revision.clone();
    };
    let output = read_text_file_for_model(ReadTextFileForModelOptions {
        cancel: &context.cancel,
        allow_partial_fallback: None,
        file_path: &file_path,
        file_system_port: file_system_port.as_ref(),
        limit,
        on_read: Some(&mut on_read),
        offset,
        trace: Some(trace),
    })
    .map_err(|error| match error {
        ReadTextError::Port(error) => map_file_system_error(error, &file_path, context),
        ReadTextError::Core(error) => error,
    })?;
    if let Some(state) = &context.read_file_state {
        update_read_file_state(
            &mut state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            cache_key,
            ReadStateUpdate {
                output: &output,
                path: &file_path,
                stat: &stat,
                range_read_revision,
                offset,
                limit,
            },
        );
    }
    let mut value = serde_json::to_value(ReadOutput::Text(output)).map_err(|error| {
        tool_failed(
            format!("Read output is not serializable: {error}"),
            Map::new(),
        )
    })?;
    if let Value::Object(map) = &mut value {
        // `{ type: "text", filePath, ... }`: the discriminator first, as the TypeScript writes it.
        let tag = map.shift_remove("type");
        let mut ordered = Map::new();
        if let Some(tag) = tag {
            ordered.insert("type".to_string(), tag);
        }
        ordered.append(map);
        *map = ordered;
    }
    record_read_file_state_metadata(context, &value, input);
    Ok(value)
}

/// `recordReadFileStateMetadata` of read.ts: the entry this Read left, for the saved tool part
/// (`createReadFileStateMetadata`, completed now).
fn record_read_file_state_metadata(context: &ToolExecutionContext, output: &Value, input: &Value) {
    let Some(record) = &context.record_read_file_state_metadata else {
        return;
    };
    let metadata = {
        let state = context.read_file_state.as_ref().map(|state| {
            state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        });
        create_read_file_state_metadata(now_ms(), output, state.as_deref(), input, "Read")
    };
    if let Some(metadata) = metadata {
        record(metadata);
    }
}

fn unported_media_kind(file_path: &str) -> Option<&'static str> {
    let lower = file_path.to_lowercase();
    let image = [".jpg", ".jpeg", ".png", ".gif", ".webp"];
    let video = [".mp4", ".mov", ".webm", ".mkv", ".m4v", ".avi"];
    if image.iter().any(|ext| lower.ends_with(ext)) {
        Some("image")
    } else if video.iter().any(|ext| lower.ends_with(ext)) {
        Some("video")
    } else {
        None
    }
}

fn map_file_system_error(
    error: zc_contracts::interfaces::file_system_port::FileSystemPortError,
    file_path: &str,
    context: &ToolExecutionContext,
) -> ToolError {
    match error.code {
        FileSystemErrorCode::NotFound => {
            let mut error_context = Map::new();
            error_context.insert("code".to_string(), Value::from("read_file_not_found"));
            error_context.insert("filePath".to_string(), Value::from(file_path));
            tool_failed(
                create_missing_read_file_message(file_path, context),
                error_context,
            )
        }
        FileSystemErrorCode::TooLarge => {
            let mut error_context = Map::new();
            error_context.insert("code".to_string(), Value::from("read_file_too_large"));
            error_context.insert("filePath".to_string(), Value::from(file_path));
            error_context.insert(
                "maxBytes".to_string(),
                Value::from(READ_MAX_FILE_SIZE_BYTES),
            );
            tool_failed(error.message.clone(), error_context)
        }
        FileSystemErrorCode::Cancelled => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "Read was cancelled before file content was returned",
            None,
        )),
        _ => Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.message,
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(error.clone())),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )),
    }
}

fn parse_read_input(input: &Value) -> Result<ReadInput, ToolError> {
    match zc_schema::zod3::parse(&read_input_schema(), input) {
        Ok(parsed) => serde_json::from_value(parsed)
            .map_err(|error| tool_failed(format!("Read input is invalid: {error}"), Map::new())),
        Err(error) => {
            // A failed Read preflight reaches the provider as <tool_use_error> text; the raw
            // issue JSON would drift from the binary and device preflight of the reference.
            let message = error.issues.iter().find_map(|issue| {
                let path_ok = issue.path.len() == 1
                    && matches!(&issue.path[0], zc_schema::issue::PathSegment::Key(key) if key == "file_path");
                (issue.code == zc_schema::zod3::Code::Custom && path_ok)
                    .then(|| issue.message.clone())
            });
            match message {
                Some(message) => {
                    let mut context = Map::new();
                    context.insert(
                        "code".to_string(),
                        Value::from("read_input_preflight_failed"),
                    );
                    Err(tool_failed(
                        format!("<tool_use_error>{message}</tool_use_error>"),
                        context,
                    ))
                }
                None => Err(tool_failed(error.to_string(), Map::new())),
            }
        }
    }
}

/// The semantic input check: PDF page ranges.
pub fn validate_read_input(input: &Value) -> ToolInputValidationResult {
    let (Some(file_path), Some(pages)) = (
        input.get("file_path").and_then(Value::as_str),
        input.get("pages").and_then(Value::as_str),
    ) else {
        return ToolInputValidationResult::Valid;
    };
    // When the page semantics live only in the runtime schema, the JSON Schema accepts any
    // string and a wrong call would pass hooks and permissions before failing in the handler.
    match get_read_pdf_pages_validation_failure(file_path, Some(pages)) {
        Some(failure) => ToolInputValidationResult::Invalid(ToolHandlerFailure {
            result: false,
            error_code: serde_json::to_value(failure.error_code)
                .ok()
                .and_then(|code| code.as_i64())
                .unwrap_or(0),
            message: failure.message,
        }),
        None => ToolInputValidationResult::Valid,
    }
}

/// The trace of a file tool's adapter calls (`createReadTrace`; Write and Edit build the same
/// one and use this).
pub(crate) fn create_read_trace(context: &ToolExecutionContext) -> TraceContext {
    let mut trace = TraceContext::new(context.trace_id.clone());
    trace.span_id = context.span_id.clone();
    trace.parent_span_id = context.parent_span_id.clone();
    trace.session_id = Some(context.session_id.clone());
    trace.turn_id = context.turn_id.clone();
    trace
}

fn normalize_cache_offset(offset: Option<i64>) -> i64 {
    offset.unwrap_or(1)
}

fn is_cached_read_fresh(entry: &ReadFileStateEntry, stat: &FileSystemStatResult) -> bool {
    if entry.is_partial_view {
        return false;
    }
    let mtime_ms = stat
        .revision
        .as_ref()
        .and_then(|revision| revision.mtime_ms)
        .or(stat.mtime_ms);
    if let (Some(cached), Some(current)) = (entry.mtime_ms, mtime_ms) {
        // The same policy as the freshness check before a write: whole milliseconds only.
        return normalize_read_file_state_mtime_ms(Some(cached))
            == normalize_read_file_state_mtime_ms(Some(current))
            && entry.size_bytes == Some(stat.size_bytes);
    }
    let revision_id = stat.revision.as_ref().map(|revision| revision.id.as_str());
    if let (Some(cached), Some(current)) = (entry.revision_id.as_deref(), revision_id)
        && !cached.is_empty()
        && !current.is_empty()
    {
        return cached == current;
    }
    entry.size_bytes == Some(stat.size_bytes)
}

/// What a finished read records in the read-file state.
struct ReadStateUpdate<'a> {
    output: &'a ReadTextOutput,
    path: &'a str,
    stat: &'a FileSystemStatResult,
    range_read_revision: Option<FileSystemRevision>,
    offset: Option<i64>,
    limit: Option<i64>,
}

fn update_read_file_state(state: &mut ReadFileStateMap, key: String, update: ReadStateUpdate<'_>) {
    let ReadStateUpdate {
        output,
        path,
        stat,
        range_read_revision,
        offset,
        limit,
    } = update;
    let revision = stat.revision.clone().or(range_read_revision);
    state.set(
        key,
        ReadFileStateEntry {
            path: path.to_string(),
            content: output.content.clone(),
            offset,
            limit,
            // A range view is not a partial view: partial means the tool cut what the model saw,
            // and Write and Edit must refuse such an incomplete view.
            is_partial_view: output.truncated_by_token_cap == Some(true),
            read_at: now_ms(),
            source_tool: Some(ReadFileStateTool::Read),
            revision_id: revision.as_ref().map(|revision| revision.id.clone()),
            mtime_ms: normalize_read_file_state_mtime_ms(
                revision
                    .as_ref()
                    .and_then(|revision| revision.mtime_ms)
                    .or(stat.mtime_ms),
            ),
            size_bytes: Some(stat.size_bytes),
        },
    );
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn create_missing_read_file_message(file_path: &str, context: &ToolExecutionContext) -> String {
    let suggestion = find_similar_filename(file_path, context);
    format!(
        "File does not exist. Note: your current working directory is {}.{}",
        context.working_directory,
        suggestion.map_or_else(String::new, |name| format!(" Did you mean {name}?"))
    )
}

/// A file beside `file_path` with the same stem, else one whose name is at most three edits
/// away (`findSimilarFilename`; edit.ts has the same function, the Edit port uses this one).
pub(crate) fn find_similar_filename(
    file_path: &str,
    context: &ToolExecutionContext,
) -> Option<String> {
    let port = context.file_system_port.as_ref()?;
    let parent = posix_dirname(file_path);
    let target_name = posix_basename(file_path, None);
    let target_stem = posix_basename(file_path, Some(&posix_extname(file_path)));
    let listed = port
        .list_directory(
            &FileSystemListDirectoryRequest {
                path: parent,
                trace: Some(create_read_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .ok()?;
    let mut entries: Vec<String> = listed
        .entries
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                FileSystemNodeKind::File | FileSystemNodeKind::Symlink
            )
        })
        .map(|entry| entry.name)
        .filter(|name| *name != target_name)
        .collect();
    // JavaScript's default sort compares UTF-16 code units.
    entries.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    if let Some(same_stem) = entries
        .iter()
        .find(|name| posix_basename(name, Some(&posix_extname(name))) == target_stem)
    {
        return Some(same_stem.clone());
    }
    entries
        .into_iter()
        .find(|name| levenshtein_distance(name, &target_name) <= 3)
}

fn levenshtein_distance(left: &str, right: &str) -> usize {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0usize; right.len() + 1];
    for left_index in 1..=left.len() {
        current[0] = left_index;
        for right_index in 1..=right.len() {
            let cost = usize::from(left[left_index - 1] != right[right_index - 1]);
            current[right_index] = (current[right_index - 1] + 1)
                .min(previous[right_index] + 1)
                .min(previous[right_index - 1] + cost);
        }
        previous.clone_from_slice(&current);
    }
    previous[right.len()]
}

/// The provider description for the current model (`resolveReadProviderDescription`): the PDF
/// line is added after the image line when the model accepts PDF documents.
pub fn resolve_read_provider_description(
    base: &str,
    context: &ToolExecutionModelContext,
) -> String {
    if !context.supports_pdf {
        return base.to_string();
    }
    let mut lines: Vec<&str> = base.split('\n').collect();
    match lines
        .iter()
        .position(|line| line.starts_with("- Reads images"))
    {
        Some(index) => {
            lines.insert(index + 1, READ_PROVIDER_PDF_DESCRIPTION_LINE);
            lines.join("\n")
        }
        None => format!("{base}\n{READ_PROVIDER_PDF_DESCRIPTION_LINE}"),
    }
}

/// The Read tool entry.
pub fn read_tool_entry() -> ToolEntry {
    let description = read_provider_description();
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Read text files and supported images from the file-system adapter without modifying files".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: read_input_json_schema(),
            output_schema: zc_contracts::tools::read::read_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "read".to_string(),
                reason: "Read only inspects file content and has no external side effects"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::Path],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::Path]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: READ_MAX_FILE_SIZE_BYTES as i64,
                max_model_bytes: READ_MAX_FILE_SIZE_BYTES as i64,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(READ_MAX_FILE_SIZE_BYTES as i64),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: Some(READ_PDF_TOOL_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::Required,
                user_visible_message: "Read was cancelled before file content was returned"
                    .to_string(),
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
            name: "Read".to_string(),
            description: Some(description.clone()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(READ_MAX_FILE_SIZE_BYTES as i64),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(read_handler),
        resolve_model_contract: Some(Arc::new(move |context: &ToolExecutionModelContext| {
            ToolModelContract {
                description: Some(resolve_read_provider_description(&description, context)),
                input_schema: Some(if context.supports_pdf {
                    read_pdf_input_json_schema()
                } else {
                    read_input_json_schema()
                }),
            }
        })),
        validate_input: Some(Arc::new(
            |input: &Value, _context: &ToolInputValidationContext| validate_read_input(input),
        )),
        format_model_content: Some(Arc::new(format_read_model_content)),
        resolve_timeout_budget_ms: Some(Arc::new(
            |input: &Value, context: Option<&ToolExecutionModelContext>| {
                let supports_pdf = context.is_some_and(|context| context.supports_pdf);
                let pdf_pages = input
                    .get("file_path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| path.to_lowercase().ends_with(".pdf"))
                    && input.get("pages").is_some_and(Value::is_string);
                (supports_pdf && pdf_pages).then_some(READ_PDF_TOOL_TIMEOUT_MS)
            },
        )),
        runtime_input_schema: Some(read_input_schema()),
        runtime_output_schema: None,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_matches_the_golden_request_and_grows_a_pdf_line() {
        let base = read_provider_description();
        assert_eq!(zc_json::utf16::len(&base), 784);
        let pdf = resolve_read_provider_description(
            &base,
            &ToolExecutionModelContext { supports_pdf: true },
        );
        assert!(pdf.contains("presents them visually.\n- Reads PDF files (.pdf)."));
    }

    #[test]
    fn unchanged_and_fallback_outputs_have_their_model_text() {
        assert_eq!(
            format_read_model_content(&json!({"type": "file_unchanged", "filePath": "/a"})),
            ModelMessageContent::Text(FILE_UNCHANGED_STUB.to_string())
        );
        assert_eq!(
            format_read_model_content(&json!("plain")),
            ModelMessageContent::Text("plain".to_string())
        );
        assert_eq!(
            format_read_model_content(&json!({"odd": 1})),
            ModelMessageContent::Text("{\"odd\":1}".to_string())
        );
    }

    #[test]
    fn binary_and_device_paths_fail_the_preflight_as_tool_use_errors() {
        let error = parse_read_input(&json!({"file_path": "/x/a.zip"})).unwrap_err();
        assert_eq!(
            error.message,
            "<tool_use_error>This tool cannot read binary files. The file appears to be a binary .zip file. Please use appropriate tools for binary file analysis.</tool_use_error>"
        );
        let device = parse_read_input(&json!({"file_path": "/dev/zero"})).unwrap_err();
        assert!(device.message.contains("this device file would block"));
    }

    #[test]
    fn levenshtein_counts_edits() {
        assert_eq!(levenshtein_distance("kitten", "sitting"), 3);
        assert_eq!(levenshtein_distance("", "abc"), 3);
        assert_eq!(levenshtein_distance("same", "same"), 0);
    }
}
