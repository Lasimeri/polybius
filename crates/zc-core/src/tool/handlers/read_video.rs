//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read-video.ts` (88 lines): the video
//! branch of Read. No transcoding or compression (the CLI has no ffmpeg): the bytes are read
//! with a size guard and returned as base64; the adapter turns the video block into the wire
//! form.
//!
//! Difference: a file-system failure other than `too_large` becomes a `tool_execution_failed`
//! `CoreError` with the port error's message and the port error as cause (the original lets the
//! thrown value through).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemPortError,
    FileSystemReadBytesRequest,
};
use zc_contracts::tools::read::{READ_VIDEO_MAX_INPUT_BYTES, ReadVideoOutput};
use zc_contracts::tracing::tracer::TraceContext;
use zc_libs::codec::base64_encode;

use crate::runtime::helpers::attachment_video::VideoInputMimeType;
use crate::tool::types::{ToolError, ToolExecutionContext};

fn read_context(context: &ToolExecutionContext) -> Map<String, Value> {
    let mut details = Map::new();
    details.insert(
        "toolCallId".to_string(),
        Value::String(context.tool_call_id.clone()),
    );
    details.insert("toolName".to_string(), Value::from("Read"));
    details
}

/// `readVideoFile(filePath, mimeType, context)`.
pub fn read_video_file(
    file_path: &str,
    mime_type: VideoInputMimeType,
    context: &ToolExecutionContext,
) -> Result<ReadVideoOutput, ToolError> {
    let Some(file_system_port) = context.file_system_port.as_ref() else {
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "FileSystemPort is not configured for Read tool",
            Some(CreateCoreErrorOptions {
                cause: None,
                context: Some(read_context(context)),
                recoverable: Some(false),
                retryable: None,
            }),
        )));
    };

    let trace = create_tool_trace(context);
    let read = file_system_port
        .read_binary_file(
            &FileSystemReadBytesRequest {
                path: file_path.to_string(),
                max_bytes: Some(READ_VIDEO_MAX_INPUT_BYTES as i64),
                trace: Some(trace),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(|error| map_read_error(error, file_path, context))?;
    if read.bytes_read == 0 {
        // An empty video would make an empty data URL that the adapter drops after Read has
        // reported success.
        let mut details = Map::new();
        details.insert("code".to_string(), Value::from("read_video_input_empty"));
        details.insert("filePath".to_string(), Value::from(file_path));
        details.extend(read_context(context));
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Cannot read an empty video file.",
            Some(CreateCoreErrorOptions {
                cause: None,
                context: Some(details),
                recoverable: Some(true),
                retryable: None,
            }),
        )));
    }
    Ok(ReadVideoOutput {
        base64: base64_encode(&read.content),
        mime_type,
        original_size: read.size_bytes,
    })
}

/// The `catch` of the original: `too_large` gets the video's own code; anything else passes.
fn map_read_error(
    error: FileSystemPortError,
    file_path: &str,
    context: &ToolExecutionContext,
) -> ToolError {
    let too_large = error.code == FileSystemErrorCode::TooLarge;
    let message = error.message.clone();
    let mut details = Map::new();
    if too_large {
        details.insert(
            "code".to_string(),
            Value::from("read_video_input_too_large"),
        );
        details.insert("filePath".to_string(), Value::from(file_path));
        details.insert(
            "maxBytes".to_string(),
            Value::from(READ_VIDEO_MAX_INPUT_BYTES as i64),
        );
        details.extend(read_context(context));
    }
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            cause: Some(Arc::new(error)),
            context: too_large.then_some(details),
            recoverable: Some(too_large),
            retryable: None,
        }),
    ))
}

/// `createToolTrace(context)`: built from the call's ids (the call's `traceContext` is not
/// used here, as in the original).
fn create_tool_trace(context: &ToolExecutionContext) -> TraceContext {
    TraceContext {
        trace_id: context.trace_id.clone(),
        query_id: None,
        span_id: context.span_id.clone(),
        parent_span_id: context.parent_span_id.clone(),
        parent_id: None,
        session_id: Some(context.session_id.clone()),
        turn_id: context.turn_id.clone(),
        attributes: None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::interfaces::file_system_port::*;
    use zc_contracts::tools::read::ReadVideoMimeType;
    use zc_rt::CancelToken;

    use super::*;

    /// A scripted file system for the readers' tests: `read_binary_file` returns `bytes` or
    /// fails with `error`, and records each request; every other method is unused.
    pub(crate) struct Files {
        pub(crate) bytes: Vec<u8>,
        pub(crate) error: Option<FileSystemErrorCode>,
        pub(crate) seen: Mutex<Vec<Value>>,
    }

    impl Files {
        pub(crate) fn new(bytes: &[u8], error: Option<FileSystemErrorCode>) -> Arc<Files> {
            Arc::new(Files {
                bytes: bytes.to_vec(),
                error,
                seen: Mutex::new(Vec::new()),
            })
        }
    }

    fn failure(code: FileSystemErrorCode, message: &str) -> FileSystemPortError {
        FileSystemPortError {
            code,
            path: None,
            message: message.to_string(),
            cause: None,
        }
    }

    macro_rules! unused {
        ($name:ident, $request:ty, $result:ty) => {
            fn $name(
                &self,
                _request: &$request,
                _options: &FileSystemOperationOptions,
                _cancel: &CancelToken,
            ) -> Result<$result, FileSystemPortError> {
                Err(failure(FileSystemErrorCode::InvalidPath, "unused"))
            }
        };
    }

    impl FileSystemPort for Files {
        unused!(
            create_directory,
            FileSystemCreateDirectoryRequest,
            FileSystemCreateDirectoryResult
        );
        unused!(
            read_text_file_range,
            FileSystemReadTextRangeRequest,
            FileSystemReadTextRangeResult
        );
        unused!(
            write_text_file,
            FileSystemWriteTextRequest,
            FileSystemWriteTextResult
        );
        unused!(
            remove_file,
            FileSystemRemoveFileRequest,
            FileSystemRemoveFileResult
        );
        unused!(
            list_directory,
            FileSystemListDirectoryRequest,
            FileSystemListDirectoryResult
        );
        unused!(
            search_files,
            FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult
        );
        unused!(
            search_text,
            FileSystemSearchTextRequest,
            FileSystemSearchTextResult
        );
        unused!(stat, FileSystemStatRequest, FileSystemStatResult);
        unused!(
            read_text_file,
            FileSystemReadTextRequest,
            FileSystemReadTextResult
        );

        fn read_binary_file(
            &self,
            request: &FileSystemReadBytesRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
            self.seen
                .lock()
                .unwrap()
                .push(serde_json::to_value(request).unwrap());
            if let Some(code) = self.error {
                return Err(failure(code, "fs too_large"));
            }
            Ok(FileSystemReadBytesResult {
                path: request.path.clone(),
                content: self.bytes.clone(),
                bytes_read: self.bytes.len() as i64,
                size_bytes: self.bytes.len() as i64,
                revision: None,
            })
        }
    }

    pub(crate) fn context(files: Option<Arc<Files>>) -> ToolExecutionContext {
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.trace_id = "t".to_string();
        context.turn_id = Some("u".to_string());
        if let Some(files) = files {
            context.file_system_port = Some(files);
        }
        context
    }

    pub(crate) fn error_json(error: &ToolError) -> Value {
        json!({
            "type": error.type_.as_str(), "message": error.message,
            "context": error.context, "recoverable": error.recoverable
        })
    }

    /// lanes/t7/readers_probe.ts, lines `vOk` to `seen` (the first).
    #[test]
    fn the_video_reader_matches_the_original() {
        let files = Files::new(b"ABC", None);
        let ok = read_video_file(
            "/v.mp4",
            ReadVideoMimeType::Mp4,
            &context(Some(files.clone())),
        )
        .unwrap();
        // The original's `type: "video"` is the tag of `ReadOutput::Video`, added by Read.
        assert_eq!(
            serde_json::to_value(ok).unwrap(),
            json!({"base64":"QUJD","mimeType":"video/mp4","originalSize":3})
        );
        assert_eq!(
            files.seen.lock().unwrap()[0],
            json!({"path":"/v.mp4","maxBytes":31457280,"trace":{"traceId":"t","sessionId":"s","turnId":"u"}})
        );
        let empty = read_video_file(
            "/v.mp4",
            ReadVideoMimeType::Mp4,
            &context(Some(Files::new(b"", None))),
        )
        .unwrap_err();
        assert_eq!(
            error_json(&empty),
            json!({"type":"tool_execution_failed","message":"Cannot read an empty video file.","context":{"code":"read_video_input_empty","filePath":"/v.mp4","toolCallId":"c","toolName":"Read"},"recoverable":true})
        );
        let large = read_video_file(
            "/v.mp4",
            ReadVideoMimeType::Mp4,
            &context(Some(Files::new(b"", Some(FileSystemErrorCode::TooLarge)))),
        )
        .unwrap_err();
        assert_eq!(
            error_json(&large),
            json!({"type":"tool_execution_failed","message":"fs too_large","context":{"code":"read_video_input_too_large","filePath":"/v.mp4","maxBytes":31457280,"toolCallId":"c","toolName":"Read"},"recoverable":true})
        );
        let no_fs = read_video_file("/v.mp4", ReadVideoMimeType::Mp4, &context(None)).unwrap_err();
        assert_eq!(
            error_json(&no_fs),
            json!({"type":"configuration_error","message":"FileSystemPort is not configured for Read tool","context":{"toolCallId":"c","toolName":"Read"},"recoverable":false})
        );
    }
}
