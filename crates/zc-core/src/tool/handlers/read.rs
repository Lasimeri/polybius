//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read.ts`: the Read tool (entry,
//! handler, input checks, model content).
//!
//! Images, videos and PDF files go to `read_image.rs`, `read_video.rs` and `read_pdf.rs`, a PDF
//! file only when the model takes PDF input (else it is read as text, as in the TypeScript).
//! What they need of the host: an image and a range of PDF pages the image processor port, a range
//! of PDF pages also the PDF document port; without it the call fails with the original's text.
//! Proven by lanes/t23/read_media_probe.out (42 cases, node 26.15.0; 24.14.0, which the original
//! pins, is not measured).
//!
//! A finished text or unchanged read hands its read-file state to the context's
//! `record_read_file_state_metadata` (none: nothing is recorded, as in the TypeScript).
//!
//! Difference: a file-system error that the original lets through as itself is wrapped in a
//! `tool_execution_failed` `CoreError` with the same message, the port's error as its cause.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemListDirectoryRequest, FileSystemNodeKind,
    FileSystemOperationOptions, FileSystemPortError, FileSystemReadTextRangeResult,
    FileSystemRevision, FileSystemStatRequest, FileSystemStatResult,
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

use crate::runtime::helpers::attachment_video::infer_video_mime_from_path;
use crate::tool::handlers::read_image::{infer_image_mime_from_path, read_image_file};
use crate::tool::handlers::read_pdf;
use crate::tool::handlers::read_text::{
    ReadTextError, ReadTextFileForModelOptions, format_read_text_output, read_text_file_for_model,
};
use crate::tool::handlers::read_video::read_video_file;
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
        // A hint about the size would make the model's content depend on whether the image was
        // scaled: only the media block goes to the model, the dimensions stay in the output.
        ReadOutput::Image(image) => media_block(
            "image",
            json!(image.mime_type),
            &image.base64,
            image.original_size,
        ),
        // As the image: the adapter's tool result projection moves the block behind the result for
        // a provider whose tool results take no video.
        ReadOutput::Video(video) => media_block(
            "video",
            json!(video.mime_type),
            &video.base64,
            video.original_size,
        ),
        ReadOutput::Pdf(pdf) => read_pdf::format_read_pdf_output(pdf),
        ReadOutput::Parts(parts) => read_pdf::format_read_pdf_pages_output(parts),
        ReadOutput::Notebook(_) => ModelMessageContent::Text(stringify_read_output_fallback(raw)),
    }
}

/// `formatReadImageOutput(output)` and `formatReadVideoOutput(output)`: one inline media block.
fn media_block(kind: &str, mime_type: Value, base64: &str, size_bytes: i64) -> ModelMessageContent {
    let media_type = mime_type.as_str().unwrap_or_default();
    read_pdf::content_blocks(json!([{
        "type": kind,
        "mediaType": media_type,
        "dataUrl": format!("data:{media_type};base64,{base64}"),
        "source": {
            "id": format!("read-{kind}"),
            "kind": "inline",
            "mimeType": media_type,
            "placeholder": format!("Read {kind}"),
            "sizeBytes": size_bytes,
        },
    }]))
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
        pages,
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

    let caught = |error: ToolError| map_reader_error(error, &file_path, context);
    if let Some(mime_type) = infer_image_mime_from_path(&file_path) {
        let image = read_image_file(&file_path, mime_type, context).map_err(caught)?;
        return output_value(&ReadOutput::Image(image));
    }
    if let Some(mime_type) = infer_video_mime_from_path(&file_path) {
        let video = read_video_file(&file_path, mime_type, context).map_err(caught)?;
        return output_value(&ReadOutput::Video(video));
    }
    let model = context.model.as_ref().and_then(|port| port.model());
    let supports_pdf = model.is_some_and(|model| model.properties().input_format.supports_pdf);
    if supports_pdf && read_pdf::is_pdf_path(&file_path) {
        let answer = read_pdf::read_pdf_file(&file_path, pages.as_deref(), context);
        return match answer.map_err(caught)? {
            Ok(output) => output_value(&output),
            // An expected refusal is the handler's value; the call runner makes the error of it.
            Err(failure) => Ok(json!({
                "result": failure.result,
                "errorCode": failure.error_code,
                "message": failure.message,
            })),
        };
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
    let value = output_value(&ReadOutput::Text(output))?;
    record_read_file_state_metadata(context, &value, input);
    Ok(value)
}

/// The output as the handler answers it.
fn output_value(output: &ReadOutput) -> Result<Value, ToolError> {
    let mut value = serde_json::to_value(output).map_err(|error| {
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

/// The handler's `catch` for a media reader: a file-system error that the reader only passed on
/// (wrapped as the cause, without a context of its own) is named as for a text file, so a missing
/// image has the text of a missing file. Every other error stays as it is.
fn map_reader_error(
    error: ToolError,
    file_path: &str,
    context: &ToolExecutionContext,
) -> ToolError {
    let cause = error.cause.as_ref().filter(|_| error.context.is_none());
    match cause.and_then(|cause| cause.downcast_ref::<FileSystemPortError>()) {
        Some(port_error) => map_file_system_error(port_error.clone(), file_path, context),
        None => error,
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

#[cfg(test)]
mod media_tests {
    use std::sync::Mutex;

    use serde::de::DeserializeOwned;
    use zc_contracts::interfaces::file_system_port::*;
    use zc_contracts::interfaces::image_processor_port::{
        ImagePrepareForModelRequest, ImagePrepareForModelResult, ImageProcessorErrorDetails,
        ImageProcessorFailure, ImageProcessorPort, ImageResizeRequest, ImageResizeResult,
        create_image_processor_error,
    };
    use zc_contracts::interfaces::pdf_document_port::{
        PdfDocumentPageCountRequest, PdfDocumentPort, PdfDocumentPortError,
        PdfDocumentRenderPagesRequest, PdfDocumentRenderedPage,
    };
    use zc_rt::CancelToken;

    use super::*;
    use crate::tool::types::ToolModelPort;
    use crate::tool::types::test_model::SessionModelPort;

    /// The three ports as lanes/t23/read_media_probe.mjs has them: they answer from the row.
    struct Ports {
        row: Value,
        asked: Mutex<Vec<Value>>,
    }

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("the row holds a value of the contract")
    }

    impl Ports {
        fn ask(&self, name: &str, request: Value) {
            let mut call = json!({ "name": name });
            for (key, value) in request.as_object().expect("a request is an object") {
                if key != "trace" {
                    call[key.as_str()] = value.clone();
                }
            }
            self.asked.lock().unwrap().push(call);
        }

        fn failure(code: &Value, path: &str) -> FileSystemPortError {
            FileSystemPortError {
                code: typed(code.clone()),
                path: Some(path.to_string()),
                message: format!("fs {}: {path}", code.as_str().unwrap()),
                cause: None,
            }
        }

        fn file(&self, path: &str) -> Result<&Value, FileSystemPortError> {
            self.row["files"]
                .get(path)
                .ok_or_else(|| Ports::failure(&json!("not_found"), path))
        }

        fn pdf_failure(&self) -> Result<(), PdfDocumentPortError> {
            match self.row["pdf"].get("error") {
                Some(code) => Err(PdfDocumentPortError::new(
                    typed(code.clone()),
                    "pdf refused",
                )),
                None => Ok(()),
            }
        }
    }

    macro_rules! refused {
        ($name:ident, $asked:literal, $request:ty, $result:ty) => {
            fn $name(
                &self,
                request: &$request,
                _options: &FileSystemOperationOptions,
                _cancel: &CancelToken,
            ) -> Result<$result, FileSystemPortError> {
                self.ask($asked, serde_json::to_value(request).unwrap());
                Err(Ports::failure(&json!("invalid_path"), &request.path))
            }
        };
    }

    impl FileSystemPort for Ports {
        refused!(
            create_directory,
            "createDirectory",
            FileSystemCreateDirectoryRequest,
            FileSystemCreateDirectoryResult
        );
        refused!(
            read_text_file,
            "readTextFile",
            FileSystemReadTextRequest,
            FileSystemReadTextResult
        );
        refused!(
            read_text_file_range,
            "readTextFileRange",
            FileSystemReadTextRangeRequest,
            FileSystemReadTextRangeResult
        );
        refused!(
            write_text_file,
            "writeTextFile",
            FileSystemWriteTextRequest,
            FileSystemWriteTextResult
        );
        refused!(
            remove_file,
            "removeFile",
            FileSystemRemoveFileRequest,
            FileSystemRemoveFileResult
        );
        refused!(
            search_files,
            "searchFiles",
            FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult
        );
        refused!(
            search_text,
            "searchText",
            FileSystemSearchTextRequest,
            FileSystemSearchTextResult
        );

        fn stat(
            &self,
            request: &FileSystemStatRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemStatResult, FileSystemPortError> {
            self.ask("stat", serde_json::to_value(request).unwrap());
            let file = self.file(&request.path)?;
            let length = file["text"].as_str().unwrap().len() as i64;
            Ok(FileSystemStatResult {
                path: request.path.clone(),
                kind: typed(file.get("kind").cloned().unwrap_or(json!("file"))),
                size_bytes: file.get("size").and_then(Value::as_i64).unwrap_or(length),
                mtime_ms: Some(1.0),
                revision: None,
            })
        }

        fn read_binary_file(
            &self,
            request: &FileSystemReadBytesRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
            self.ask("readBinaryFile", serde_json::to_value(request).unwrap());
            let file = self.file(&request.path)?;
            if let Some(code) = file.get("error") {
                return Err(Ports::failure(code, &request.path));
            }
            let content = file["text"].as_str().unwrap().as_bytes().to_vec();
            Ok(FileSystemReadBytesResult {
                path: request.path.clone(),
                bytes_read: content.len() as i64,
                size_bytes: content.len() as i64,
                content,
                revision: None,
            })
        }

        fn list_directory(
            &self,
            request: &FileSystemListDirectoryRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemListDirectoryResult, FileSystemPortError> {
            self.ask("listDirectory", serde_json::to_value(request).unwrap());
            let entries: Vec<FileSystemListDirectoryEntry> = self.row["files"]
                .as_object()
                .unwrap()
                .keys()
                .map(|path| FileSystemListDirectoryEntry {
                    kind: FileSystemNodeKind::File,
                    name: posix_basename(path, None),
                    path: path.clone(),
                })
                .collect();
            Ok(FileSystemListDirectoryResult {
                duration_ms: 0,
                num_entries: entries.len() as i64,
                entries,
                path: request.path.clone(),
            })
        }
    }

    impl ImageProcessorPort for Ports {
        fn resize_to_fit(
            &self,
            _request: &ImageResizeRequest,
            _cancel: &CancelToken,
        ) -> Result<ImageResizeResult, ImageProcessorFailure> {
            unreachable!("Read never resizes")
        }

        fn prepare_for_model(
            &self,
            request: &ImagePrepareForModelRequest,
            _cancel: &CancelToken,
        ) -> Result<ImagePrepareForModelResult, ImageProcessorFailure> {
            self.ask(
                "prepareForModel",
                json!({
                    "maxBase64Bytes": request.max_base64_bytes,
                    "maxDimension": request.max_dimension, "maxRawBytes": request.max_raw_bytes,
                    "maxTokens": request.max_tokens, "mediaType": request.media_type,
                    "tokenToBase64CharRatio": request.token_to_base64_char_ratio,
                    "data": request.data,
                }),
            );
            let image = &self.row["image"];
            if let Some(code) = image.get("error") {
                return Err(create_image_processor_error(ImageProcessorErrorDetails {
                    code: typed(code.clone()),
                    message: "image refused".to_string(),
                    cause: None,
                })
                .into());
            }
            Ok(ImagePrepareForModelResult {
                data: vec![1, 2, 3],
                media_type: image
                    .get("mediaType")
                    .and_then(Value::as_str)
                    .unwrap_or(&request.media_type)
                    .to_string(),
                original_width: Some(40),
                original_height: Some(30),
                width: Some(20),
                height: Some(15),
                resized: true,
                compressed: true,
                original_size_bytes: request.data.len() as i64,
                strategy: typed(json!("resized")),
                transformed_size_bytes: 3,
            })
        }
    }

    impl PdfDocumentPort for Ports {
        fn get_page_count(
            &self,
            request: &PdfDocumentPageCountRequest,
            _cancel: &CancelToken,
        ) -> Result<Option<i64>, PdfDocumentPortError> {
            self.ask("getPageCount", json!({ "filePath": request.file_path }));
            self.pdf_failure()?;
            Ok(self.row["pdf"].get("count").and_then(Value::as_i64))
        }

        fn render_pages(
            &self,
            request: &PdfDocumentRenderPagesRequest,
            _cancel: &CancelToken,
        ) -> Result<Vec<PdfDocumentRenderedPage>, PdfDocumentPortError> {
            self.ask(
                "renderPages",
                json!({ "filePath": request.file_path, "firstPage": request.first_page,
                    "lastPage": request.last_page }),
            );
            self.pdf_failure()?;
            let pages = self.row["pdf"]["pages"].as_array().unwrap();
            Ok(pages
                .iter()
                .map(|page| PdfDocumentRenderedPage {
                    data: typed(page["data"].clone()),
                    media_type: typed(page["mediaType"].clone()),
                    page_number: page["pageNumber"].as_i64().unwrap(),
                })
                .collect())
        }
    }

    /// What differs between the row and the port, by the row's own field names.
    fn differences(row: &Value) -> Vec<String> {
        let ports = Arc::new(Ports {
            row: row.clone(),
            asked: Mutex::new(Vec::new()),
        });
        let mut context =
            ToolExecutionContext::new("call-1", "session-1", "/w", "/w", CancelToken::new());
        context.file_system_port = Some(ports.clone());
        if row.get("image").is_some() {
            context.image_processor_port = Some(ports.clone());
        }
        if row.get("pdf").is_some() {
            context.pdf_document_port = Some(ports.clone());
        }
        if let Some(model) = row["model"].as_object() {
            let port = SessionModelPort::with_properties(|properties| {
                properties.input_format.supports_pdf = model["supportsPdf"] == true;
                properties.input_format.supports_image = model["supportsImage"] == true;
            });
            context.model = Some(Arc::new(port) as Arc<dyn ToolModelPort>);
        }
        let text = zc_json::stringify::to_string;
        let mut wrong = Vec::new();
        let mut compare = |field: &str, port: Value| {
            let original = row.get(field).cloned().unwrap_or(Value::Null);
            if text(&port) != text(&original) {
                wrong.push(format!("{}.{field}: {}", row["name"], text(&port)));
            }
        };
        let answer = (read_tool_entry().handler)(&row["input"], &context);
        match answer {
            Ok(output) => {
                let content = format_read_model_content(&output);
                let content = serde_json::to_value(content).unwrap();
                // As values, not as text, where the order of a contract struct's keys is not the
                // original's: `sizeBytes` before `placeholder` in a block's `source`, and
                // `pageNumber` last in a page of the output.
                let same = content == row["content"];
                compare(
                    "content",
                    if same {
                        row["content"].clone()
                    } else {
                        content
                    },
                );
                let same = output["type"] == "parts" && output == row["output"];
                compare("output", if same { row["output"].clone() } else { output });
            }
            Err(error) => {
                // An error of a port or of the input's schema passes through the original as
                // itself, without type and context; here it is wrapped.
                let raw = row["thrown"]["type"].is_null();
                let type_ = if raw {
                    Value::Null
                } else {
                    json!(error.type_.as_str())
                };
                let context = error.context.filter(|context| !(raw && context.is_empty()));
                compare(
                    "thrown",
                    json!({ "type": type_, "message": error.message, "context": context }),
                );
            }
        }
        // The original prepares all pages at once, the port one after the other: a refusal of the
        // first page ends the port's calls (the header of read_pdf.rs).
        let one_by_one = row["name"] == "pdf-pages-refused-by-the-processor";
        if !one_by_one && *ports.asked.lock().unwrap() != *row["asked"].as_array().unwrap() {
            let asked = Value::Array(ports.asked.lock().unwrap().clone());
            wrong.push(format!("{}.asked: {}", row["name"], text(&asked)));
        }
        wrong
    }

    /// lanes/t23/read_media_probe.out: the original's handler and model content on 42 cases
    /// (node 26.15.0; 24.14.0, which the original pins, is not measured).
    #[test]
    fn images_videos_and_pdf_files_are_read_as_the_original_reads_them() {
        let record = include_str!("../../../../../lanes/t23/read_media_probe.out");
        let rows: Vec<Value> = record
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["type"] == "read")
            .collect();
        let wrong: Vec<Vec<String>> = rows
            .iter()
            .map(differences)
            .filter(|wrong| !wrong.is_empty())
            .collect();
        assert_eq!(rows.len(), 42);
        let first: Vec<String> = wrong
            .iter()
            .map(|wrong| wrong[0].chars().take(220).collect())
            .collect();
        assert!(
            wrong.is_empty(),
            "{} of 42 differ:\n{}",
            wrong.len(),
            first.join("\n")
        );
    }
}
