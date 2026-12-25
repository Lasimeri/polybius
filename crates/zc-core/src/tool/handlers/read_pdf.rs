//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read-pdf.ts` (383 lines): Read's
//! PDF path. Without `pages` the whole file goes to the model as a native PDF block (bounded in
//! size and page count); with `pages` the range is rendered to images through the PDF document
//! port and prepared for the model through the image processor port.
//!
//! Differences:
//! - `supportsImagesForExecution` reads `context.model.properties.inputFormat.supportsImage`
//!   through `ToolModelPort::model`; a model port that wraps no session model answers `None`
//!   (the original's `undefined` for a context without a model: the image check never refuses).
//! - The model-context helpers that read.rs already carries (`resolveReadProviderDescription`,
//!   `resolveReadInputSchema`, `resolveReadTimeoutBudgetMs`, Read's own `READ_PDF_TOOL_TIMEOUT_MS`)
//!   stay in read.rs (lane t1); this file holds them too, one to one, over the Rust
//!   `ToolExecutionModelContext` (`supports_pdf`).
//! - The stats, page renders and image preparations run one after the other (the original's
//!   `Promise.all` over the pages), then the pages are sorted by number as in the original.
//! - `Buffer.toString("base64")` is the standard alphabet with padding (`encode_base64`).
//! - A thrown port error is a `CoreError` (`tool_execution_failed`) with the port error's
//!   message; a cancelled PDF call is `tool_cancelled` and recoverable, as the original's
//!   `rethrowPdfCancellation`.

use serde_json::{Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemNodeKind, FileSystemOperationOptions, FileSystemPortError,
    FileSystemReadBytesRequest, FileSystemStatRequest,
};
use zc_contracts::interfaces::image_processor_port::ImagePrepareForModelRequest;
use zc_contracts::interfaces::pdf_document_port::{
    PdfDocumentErrorCode, PdfDocumentPageCountRequest, PdfDocumentPortError,
    PdfDocumentRenderPagesRequest,
};
use zc_contracts::model::index::{JsonSchema, ModelMessageContent, ModelMessageContentBlock};
use zc_contracts::tools::read::{
    READ_IMAGE_MAX_BASE64_BYTES, READ_IMAGE_MAX_DIMENSION, READ_IMAGE_TARGET_BYTES,
    READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO, READ_MAX_OUTPUT_TOKENS, ReadImageDimensions,
    ReadImageMimeType, ReadImageOutput, ReadOutput, ReadPartPage, ReadPartPageType,
    ReadPartsOutput, ReadPdfOutput, read_input_json_schema, read_pdf_input_json_schema,
};
use zc_contracts::tools::read_pdf::{
    READ_PDF_EXTRACT_MAX_INPUT_BYTES, READ_PDF_MAX_PAGES_PER_REQUEST,
    READ_PDF_NATIVE_MAX_INPUT_BYTES, READ_PDF_NATIVE_MAX_PAGES, READ_PDF_RENDER_TIMEOUT_MS,
    ReadErrorCode, parse_read_pdf_page_range,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::handlers::read::create_read_trace;
use crate::tool::types::{
    ToolError, ToolExecutionContext, ToolExecutionModelContext, ToolHandlerFailure,
};

const READ_PROVIDER_PDF_DESCRIPTION_LINE: &str = "- Reads PDFs via the `pages` parameter (e.g. \"1-5\", max 20 pages/request; required for PDFs over 10 pages).";

/// `READ_PDF_TOOL_TIMEOUT_MS`.
pub const READ_PDF_TOOL_TIMEOUT_MS: i64 = READ_PDF_RENDER_TIMEOUT_MS as i64 + 30_000;

/// `READ_ERROR_CODE_BY_PDF_DOCUMENT_ERROR`: `None` for `cancelled`.
fn read_error_code_by_pdf_document_error(code: PdfDocumentErrorCode) -> Option<ReadErrorCode> {
    match code {
        PdfDocumentErrorCode::Cancelled => None,
        PdfDocumentErrorCode::Corrupted => Some(ReadErrorCode::PdfInvalid),
        PdfDocumentErrorCode::IoError => Some(ReadErrorCode::PdfIoError),
        PdfDocumentErrorCode::PageOutOfRange => Some(ReadErrorCode::PdfPageOutOfRange),
        PdfDocumentErrorCode::PasswordProtected => Some(ReadErrorCode::PdfPasswordProtected),
        PdfDocumentErrorCode::PermissionDenied => Some(ReadErrorCode::PdfPermissionDenied),
        PdfDocumentErrorCode::ProcessFailed => Some(ReadErrorCode::PdfProcessFailed),
        PdfDocumentErrorCode::Timeout => Some(ReadErrorCode::PdfTimeout),
        PdfDocumentErrorCode::Unavailable => Some(ReadErrorCode::PdfConfigurationError),
    }
}

/// `isPdfPath(filePath)`.
pub fn is_pdf_path(file_path: &str) -> bool {
    file_path.to_lowercase().ends_with(".pdf")
}

/// `supportsPdfForExecution(context)`.
pub fn supports_pdf_for_execution(context: &ToolExecutionModelContext) -> bool {
    context.supports_pdf
}

/// `supportsImagesForExecution(context)`.
/// `context.model?.properties.inputFormat.supportsImage`: `None` without a session model.
fn supports_images_for_execution(context: &ToolExecutionContext) -> Option<bool> {
    context
        .model
        .as_ref()
        .and_then(|port| port.model())
        .map(|model| model.properties().input_format.supports_image)
}

/// `resolveReadInputSchema(context)`.
pub fn resolve_read_input_schema(context: &ToolExecutionModelContext) -> JsonSchema {
    if supports_pdf_for_execution(context) {
        read_pdf_input_json_schema()
    } else {
        read_input_json_schema()
    }
}

/// `resolveReadProviderDescription(baseDescription, context)`.
pub fn resolve_read_provider_description(
    base_description: &str,
    context: &ToolExecutionModelContext,
) -> String {
    if !supports_pdf_for_execution(context) {
        return base_description.to_string();
    }
    let mut lines: Vec<&str> = base_description.split('\n').collect();
    match lines
        .iter()
        .position(|line| line.starts_with("- Reads images"))
    {
        None => format!("{base_description}\n{READ_PROVIDER_PDF_DESCRIPTION_LINE}"),
        Some(index) => {
            lines.insert(index + 1, READ_PROVIDER_PDF_DESCRIPTION_LINE);
            lines.join("\n")
        }
    }
}

/// `resolveReadTimeoutBudgetMs(input, context)`.
pub fn resolve_read_timeout_budget_ms(
    input: &Value,
    context: Option<&ToolExecutionModelContext>,
) -> Option<i64> {
    let context = context?;
    if !supports_pdf_for_execution(context) {
        return None;
    }
    let input = input.as_object()?;
    let is_pdf = input
        .get("file_path")
        .and_then(Value::as_str)
        .is_some_and(is_pdf_path);
    (is_pdf && input.get("pages").is_some_and(Value::is_string)).then_some(READ_PDF_TOOL_TIMEOUT_MS)
}

/// The answer of `readPdfFile`: an output, or a handler failure.
pub type ReadPdfResult = Result<ReadOutput, ToolHandlerFailure>;

fn tool_failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

/// A file-system error the original lets through: the port's error stays the cause, for the
/// handler's own `catch` (read.rs) asks for its code.
fn file_system_failed(error: FileSystemPortError) -> ToolError {
    let message = error.message.clone();
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            cause: Some(std::sync::Arc::new(error)),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// `readPdfFile({ filePath, pages }, context)`.
pub fn read_pdf_file(
    file_path: &str,
    pages: Option<&str>,
    context: &ToolExecutionContext,
) -> Result<ReadPdfResult, ToolError> {
    if pages.is_some() && supports_images_for_execution(context) == Some(false) {
        return Ok(Err(failure(
            ReadErrorCode::PdfPagesImagesUnsupported,
            "The current model supports PDF input but does not support image input; remove the pages parameter.",
        )));
    }
    let Some(file_system_port) = context.file_system_port.as_deref() else {
        return Ok(Err(failure(
            ReadErrorCode::PdfConfigurationError,
            "FileSystemPort is not configured for Read tool.",
        )));
    };
    let trace = create_read_trace(context);
    let stat = file_system_port
        .stat(
            &FileSystemStatRequest {
                path: file_path.to_string(),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failed)?;
    if stat.kind != FileSystemNodeKind::File {
        return Ok(Err(failure(
            ReadErrorCode::PdfInvalid,
            &format!("Path is not a regular file: {file_path}"),
        )));
    }
    if stat.size_bytes == 0 {
        return Ok(Err(failure(
            ReadErrorCode::PdfInvalid,
            &format!("PDF file is empty: {file_path}"),
        )));
    }

    match pages {
        None => read_native_pdf(file_path, stat.size_bytes, &trace, context),
        Some(pages) => read_pdf_pages(file_path, pages, stat.size_bytes, &trace, context),
    }
}

/// `readNativePdf(filePath, sizeBytes, trace, context)`.
fn read_native_pdf(
    file_path: &str,
    size_bytes: i64,
    trace: &TraceContext,
    context: &ToolExecutionContext,
) -> Result<ReadPdfResult, ToolError> {
    if size_bytes > READ_PDF_NATIVE_MAX_INPUT_BYTES as i64 {
        return Ok(Err(failure(
            ReadErrorCode::PdfTooLarge,
            &format!(
                "PDF file exceeds maximum allowed size of {}.",
                format_file_size(READ_PDF_NATIVE_MAX_INPUT_BYTES as f64)
            ),
        )));
    }

    if let Some(pdf_document_port) = context.pdf_document_port.as_deref() {
        match pdf_document_port.get_page_count(
            &PdfDocumentPageCountRequest {
                file_path: file_path.to_string(),
                trace: trace.clone(),
            },
            &context.cancel,
        ) {
            Ok(Some(page_count)) if page_count > READ_PDF_NATIVE_MAX_PAGES as i64 => {
                return Ok(Err(failure(
                    ReadErrorCode::PdfTooManyPages,
                    &format!(
                        "This PDF has {page_count} pages, which is too many to read at once. Use the pages parameter to read specific page ranges (e.g., pages: \"1-5\"). Maximum {READ_PDF_MAX_PAGES_PER_REQUEST} pages per request."
                    ),
                )));
            }
            Ok(_) => {}
            Err(error) => {
                rethrow_pdf_cancellation(&error)?;
                return Err(tool_failed(&error.message));
            }
        }
    }

    let Some(file_system_port) = context.file_system_port.as_deref() else {
        return Ok(Err(failure(
            ReadErrorCode::PdfConfigurationError,
            "FileSystemPort is not configured for Read tool.",
        )));
    };
    let read = file_system_port
        .read_binary_file(
            &FileSystemReadBytesRequest {
                path: file_path.to_string(),
                max_bytes: Some(READ_PDF_NATIVE_MAX_INPUT_BYTES as i64),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failed)?;
    if !has_pdf_magic(&read.content) {
        return Ok(Err(failure(
            ReadErrorCode::PdfInvalid,
            &format!("File is not a valid PDF (missing %PDF- header): {file_path}"),
        )));
    }
    Ok(Ok(ReadOutput::Pdf(ReadPdfOutput {
        file_path: file_path.to_string(),
        base64: encode_base64(&read.content),
        original_size: read.size_bytes,
        pages: None,
    })))
}

/// `readPdfPages(filePath, pagesInput, sizeBytes, trace, context)`.
fn read_pdf_pages(
    file_path: &str,
    pages_input: &str,
    size_bytes: i64,
    trace: &TraceContext,
    context: &ToolExecutionContext,
) -> Result<ReadPdfResult, ToolError> {
    if size_bytes > READ_PDF_EXTRACT_MAX_INPUT_BYTES as i64 {
        return Ok(Err(failure(
            ReadErrorCode::PdfTooLarge,
            &format!(
                "PDF file exceeds maximum allowed size for text extraction ({}).",
                format_file_size(READ_PDF_EXTRACT_MAX_INPUT_BYTES as f64)
            ),
        )));
    }
    let Some(range) = parse_read_pdf_page_range(pages_input) else {
        return Ok(Err(failure(
            ReadErrorCode::PdfInvalid,
            &format!(
                "Invalid pages parameter: \"{pages_input}\". Use formats like \"1-5\", \"3\", or \"10-20\". Pages are 1-indexed."
            ),
        )));
    };
    let last_page = match range.last_page {
        Some(last_page) if last_page - range.first_page < READ_PDF_MAX_PAGES_PER_REQUEST => {
            last_page
        }
        _ => {
            return Ok(Err(failure(
                ReadErrorCode::PdfInvalid,
                &format!(
                    "Page range \"{pages_input}\" exceeds maximum of {READ_PDF_MAX_PAGES_PER_REQUEST} pages per request. Please use a smaller range."
                ),
            )));
        }
    };
    let Some(pdf_document_port) = context.pdf_document_port.as_deref() else {
        return Ok(Err(failure(
            ReadErrorCode::PdfConfigurationError,
            "PDF page extraction is not configured in this runtime.",
        )));
    };
    let Some(image_processor_port) = context.image_processor_port.as_deref() else {
        return Ok(Err(failure(
            ReadErrorCode::PdfConfigurationError,
            "ImageProcessorPort is not configured for PDF page extraction.",
        )));
    };

    let rendered_pages = match pdf_document_port.render_pages(
        &PdfDocumentRenderPagesRequest {
            file_path: file_path.to_string(),
            trace: trace.clone(),
            first_page: range.first_page,
            last_page,
        },
        &context.cancel,
    ) {
        Ok(pages) => pages,
        Err(error) => {
            rethrow_pdf_cancellation(&error)?;
            return match read_error_code_by_pdf_document_error(error.code) {
                None => Err(tool_failed(&error.message)),
                Some(error_code) => Ok(Err(failure(error_code, &error.message))),
            };
        }
    };

    let mut prepared_pages = Vec::with_capacity(rendered_pages.len());
    for page in &rendered_pages {
        let page_media_type = serde_json::to_value(page.media_type)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default();
        let prepared = image_processor_port
            .prepare_for_model(
                &ImagePrepareForModelRequest {
                    data: page.data.clone(),
                    media_type: page_media_type.clone(),
                    max_dimension: i64::from(READ_IMAGE_MAX_DIMENSION),
                    trace: Some(trace.clone()),
                    max_base64_bytes: READ_IMAGE_MAX_BASE64_BYTES as i64,
                    max_raw_bytes: READ_IMAGE_TARGET_BYTES as i64,
                    max_tokens: Some(READ_MAX_OUTPUT_TOKENS as i64),
                    token_to_base64_char_ratio: Some(READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO),
                },
                &context.cancel,
            )
            .map_err(|error| {
                if context.cancel.is_cancelled() {
                    Box::new(create_core_error(
                        CoreErrorType::ToolCancelled,
                        "This operation was aborted",
                        None::<CreateCoreErrorOptions>,
                    ))
                } else {
                    tool_failed(&error.to_string())
                }
            })?;
        let mime_type = if is_read_image_mime(&prepared.media_type) {
            prepared.media_type.clone()
        } else {
            page_media_type
        };
        let mime_type: ReadImageMimeType = serde_json::from_value(Value::String(mime_type))
            .map_err(|error| tool_failed(&error.to_string()))?;
        let strategy = serde_json::to_value(prepared.strategy)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string));
        prepared_pages.push(ReadPartPage {
            type_: ReadPartPageType::Image,
            image: ReadImageOutput {
                base64: encode_base64(&prepared.data),
                mime_type,
                original_size: page.data.len() as i64,
                transformed_size: Some(prepared.transformed_size_bytes),
                resized: Some(prepared.resized),
                compressed: Some(prepared.compressed),
                compression_strategy: strategy,
                dimensions: Some(ReadImageDimensions {
                    original_width: prepared.original_width,
                    original_height: prepared.original_height,
                    display_width: prepared.width,
                    display_height: prepared.height,
                }),
            },
            page_number: page.page_number,
        });
    }
    prepared_pages.sort_by_key(|page| page.page_number);
    Ok(Ok(ReadOutput::Parts(ReadPartsOutput {
        file_path: file_path.to_string(),
        num_parts: prepared_pages.len() as i64,
        original_size: size_bytes,
        pages: prepared_pages,
    })))
}

/// `rethrowPdfCancellation(error, signal)`: a cancelled PDF call is `tool_cancelled`. The
/// original's second branch rethrows the error itself when the signal fired; the callers here
/// fail with the error's message on every path that is not a mapped failure.
fn rethrow_pdf_cancellation(error: &PdfDocumentPortError) -> Result<(), ToolError> {
    if error.code == PdfDocumentErrorCode::Cancelled {
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            &error.message,
            Some(CreateCoreErrorOptions {
                cause: Some(std::sync::Arc::new(error.clone())),
                recoverable: Some(true),
                ..Default::default()
            }),
        )));
    }
    Ok(())
}

/// The blocks of a literal in the original's key order.
pub(crate) fn content_blocks(blocks: Value) -> ModelMessageContent {
    match serde_json::from_value::<Vec<ModelMessageContentBlock>>(blocks) {
        Ok(blocks) => ModelMessageContent::Blocks(blocks),
        Err(error) => ModelMessageContent::Text(error.to_string()),
    }
}

/// `basename(path)` (POSIX).
fn basename(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

/// `formatReadPdfOutput(output)`.
pub fn format_read_pdf_output(output: &ReadPdfOutput) -> ModelMessageContent {
    let name = basename(&output.file_path);
    content_blocks(json!([
        {
            "type": "text",
            "text": format!(
                "PDF file read: {} ({})",
                output.file_path,
                format_file_size(output.original_size as f64)
            ),
        },
        {
            "type": "file",
            "mediaType": "application/pdf",
            "name": name,
            "dataUrl": format!("data:application/pdf;base64,{}", output.base64),
            "source": {
                "id": "read-pdf",
                "kind": "inline",
                "mimeType": "application/pdf",
                "placeholder": name,
                "sizeBytes": output.original_size,
            },
        },
    ]))
}

/// `formatReadPdfPagesOutput(output)`.
pub fn format_read_pdf_pages_output(output: &ReadPartsOutput) -> ModelMessageContent {
    let mut blocks = vec![json!({
        "type": "text",
        "text": format!(
            "PDF pages extracted: {} page(s) from {} ({})",
            output.num_parts,
            output.file_path,
            format_file_size(output.original_size as f64)
        ),
    })];
    for page in &output.pages {
        let mime_type = serde_json::to_value(page.image.mime_type).unwrap_or(Value::Null);
        let mime = mime_type.as_str().unwrap_or_default();
        blocks.push(json!({
            "type": "image",
            "mediaType": mime,
            "dataUrl": format!("data:{mime};base64,{}", page.image.base64),
            "source": {
                "id": format!("read-pdf-page-{}", page.page_number),
                "kind": "inline",
                "mimeType": mime,
                "placeholder": format!("PDF page {}", page.page_number),
                "sizeBytes": page.image.transformed_size.unwrap_or(page.image.original_size),
            },
        }));
    }
    content_blocks(Value::Array(blocks))
}

/// `formatFileSize(bytes)`.
pub fn format_file_size(bytes: f64) -> String {
    if bytes < 1024.0 {
        return format!("{} bytes", zc_json::number::to_js_string(bytes));
    }
    if bytes < 1024.0 * 1024.0 {
        return format!("{}KB", one_decimal(bytes / 1024.0));
    }
    if bytes < 1024.0 * 1024.0 * 1024.0 {
        return format!("{}MB", one_decimal(bytes / (1024.0 * 1024.0)));
    }
    format!("{}GB", one_decimal(bytes / (1024.0 * 1024.0 * 1024.0)))
}

/// `oneDecimal(value)`: `toFixed(1)` with a trailing `.0` dropped.
fn one_decimal(value: f64) -> String {
    let fixed = zc_json::number::to_fixed(value, 1);
    match fixed.strip_suffix(".0") {
        Some(whole) => whole.to_string(),
        None => fixed,
    }
}

/// `hasPdfMagic(data)`.
fn has_pdf_magic(data: &[u8]) -> bool {
    data.len() >= 5 && &data[..5] == b"%PDF-"
}

/// `isReadImageMime(value)`.
fn is_read_image_mime(value: &str) -> bool {
    matches!(
        value,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    )
}

/// `failure(errorCode, message)`.
fn failure(error_code: ReadErrorCode, message: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: error_code.code(),
        message: message.to_string(),
    }
}

/// `Buffer.from(bytes).toString("base64")`.
fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(ALPHABET[(triple >> 18) as usize & 63]));
        out.push(char::from(ALPHABET[(triple >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(ALPHABET[(triple >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(ALPHABET[triple as usize & 63])
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t7/read_pdf_model_probe.ts: `pages` under a model without image input is refused
    /// (code 10); with image input, and without a model, the call goes on (here to the missing
    /// FileSystemPort, code 11).
    #[test]
    fn pages_follow_the_session_model_image_input() {
        use std::sync::Arc;

        use zc_rt::CancelToken;

        use crate::tool::types::ToolModelPort;
        use crate::tool::types::test_model::SessionModelPort;
        let answer = |model: Option<SessionModelPort>| {
            let mut context = ToolExecutionContext::new("c", "s", "w", "w", CancelToken::new());
            context.model = model.map(|model| Arc::new(model) as Arc<dyn ToolModelPort>);
            let Err(failure) = read_pdf_file("a.pdf", Some("1"), &context).unwrap() else {
                panic!("fails");
            };
            serde_json::to_string(&failure).unwrap()
        };
        assert_eq!(
            answer(Some(SessionModelPort::with_properties(|properties| {
                properties.input_format.supports_image = false;
            }))),
            r#"{"result":false,"errorCode":10,"message":"The current model supports PDF input but does not support image input; remove the pages parameter."}"#
        );
        let missing_port = r#"{"result":false,"errorCode":11,"message":"FileSystemPort is not configured for Read tool."}"#;
        assert_eq!(answer(Some(SessionModelPort::new("p", "m"))), missing_port);
        assert_eq!(answer(None), missing_port);
    }

    /// lanes/t7/bash_read_probe.ts, lines `pdf*`.
    #[test]
    fn the_helpers_answer_as_the_original() {
        assert_eq!(format_file_size(1000.0), "1000 bytes");
        assert_eq!(format_file_size(1280.0), "1.3KB");
        assert_eq!(format_file_size(2048.0), "2KB");
        assert_eq!(format_file_size(20.0 * 1024.0 * 1024.0), "20MB");
        assert_eq!(format_file_size(1.5 * 1024.0 * 1024.0 * 1024.0), "1.5GB");
        assert_eq!(encode_base64(b"%PDF-1"), "JVBERi0x");
        assert_eq!(encode_base64(b"ab"), "YWI=");
        assert!(is_pdf_path("A.PDF"));
        let input = json!({ "file_path": "a.pdf", "pages": "1-2" });
        let pdf = ToolExecutionModelContext { supports_pdf: true };
        assert_eq!(
            resolve_read_timeout_budget_ms(&input, Some(&pdf)),
            Some(150_000)
        );
        assert_eq!(
            resolve_read_provider_description("a\n- Reads images x\nb", &pdf),
            format!("a\n- Reads images x\n{READ_PROVIDER_PDF_DESCRIPTION_LINE}\nb")
        );
    }

    #[test]
    fn a_missing_file_system_port_is_a_configuration_failure() {
        let context =
            ToolExecutionContext::new("c", "s", "work", "work", zc_rt::CancelToken::new());
        let answer = read_pdf_file("a.pdf", None, &context).expect("no throw");
        let failure = answer.expect_err("failure");
        assert_eq!(
            failure.error_code,
            ReadErrorCode::PdfConfigurationError.code()
        );
        assert_eq!(
            failure.message,
            "FileSystemPort is not configured for Read tool."
        );
    }
}
