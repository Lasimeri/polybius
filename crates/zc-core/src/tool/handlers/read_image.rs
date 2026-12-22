//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/read-image.ts` (160 lines): the image
//! branch of Read. The bytes are read with a size guard and handed to the image processor port,
//! which fits them to the model's limits (dimension, raw and base64 bytes, tokens).
//!
//! Difference: a file-system or image-processor failure the original lets through becomes a
//! `tool_execution_failed` `CoreError` with the failure's message and the failure as cause; a
//! cancelled processor call becomes `tool_cancelled`.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemReadBytesRequest,
};
use zc_contracts::interfaces::image_processor_port::{
    ImagePrepareForModelRequest, ImageProcessorFailure,
};
use zc_contracts::tools::read::{
    READ_IMAGE_MAX_BASE64_BYTES, READ_IMAGE_MAX_DIMENSION, READ_IMAGE_MAX_INPUT_BYTES,
    READ_IMAGE_TARGET_BYTES, READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO, READ_MAX_OUTPUT_TOKENS,
    ReadImageDimensions, ReadImageMimeType, ReadImageOutput,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_libs::codec::base64_encode;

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

fn configuration_error(message: &str, context: &ToolExecutionContext) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        message,
        Some(CreateCoreErrorOptions {
            cause: None,
            context: Some(read_context(context)),
            recoverable: Some(false),
            retryable: None,
        }),
    ))
}

fn passed_through(
    message: &str,
    cause: Arc<dyn std::error::Error + Send + Sync>,
    type_: CoreErrorType,
) -> ToolError {
    Box::new(create_core_error(
        type_,
        message,
        Some(CreateCoreErrorOptions {
            cause: Some(cause),
            context: None,
            recoverable: None,
            retryable: None,
        }),
    ))
}

/// `readImageFile(filePath, mimeType, context)`.
pub fn read_image_file(
    file_path: &str,
    mime_type: ReadImageMimeType,
    context: &ToolExecutionContext,
) -> Result<ReadImageOutput, ToolError> {
    let Some(file_system_port) = context.file_system_port.as_ref() else {
        return Err(configuration_error(
            "FileSystemPort is not configured for Read tool",
            context,
        ));
    };
    let Some(image_processor_port) = context.image_processor_port.as_ref() else {
        return Err(configuration_error(
            "ImageProcessorPort is not configured for image Read",
            context,
        ));
    };

    let trace = create_tool_trace(context);
    let read = file_system_port
        .read_binary_file(
            &FileSystemReadBytesRequest {
                path: file_path.to_string(),
                max_bytes: Some(READ_IMAGE_MAX_INPUT_BYTES as i64),
                trace: Some(trace.clone()),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(|error| {
            if error.code != FileSystemErrorCode::TooLarge {
                let message = error.message.clone();
                return passed_through(
                    &message,
                    Arc::new(error),
                    CoreErrorType::ToolExecutionFailed,
                );
            }
            let mut details = Map::new();
            details.insert(
                "code".to_string(),
                Value::from("read_image_input_too_large"),
            );
            details.insert("filePath".to_string(), Value::from(file_path));
            details.insert(
                "maxBytes".to_string(),
                Value::from(READ_IMAGE_MAX_INPUT_BYTES as i64),
            );
            details.extend(read_context(context));
            let message = error.message.clone();
            Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                &message,
                Some(CreateCoreErrorOptions {
                    cause: Some(Arc::new(error)),
                    context: Some(details),
                    recoverable: Some(true),
                    retryable: None,
                }),
            ))
        })?;

    let media_type = serde_json::to_value(mime_type)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    let prepared = image_processor_port
        .prepare_for_model(
            &ImagePrepareForModelRequest {
                data: read.content,
                max_base64_bytes: READ_IMAGE_MAX_BASE64_BYTES as i64,
                max_dimension: i64::from(READ_IMAGE_MAX_DIMENSION),
                max_raw_bytes: READ_IMAGE_TARGET_BYTES as i64,
                max_tokens: Some(READ_MAX_OUTPUT_TOKENS as i64),
                media_type,
                token_to_base64_char_ratio: Some(READ_IMAGE_TOKEN_TO_BASE64_CHAR_RATIO),
                trace: Some(trace),
            },
            &context.cancel,
        )
        .map_err(|failure| match failure {
            ImageProcessorFailure::Cancelled(reason) => passed_through(
                &reason.to_string(),
                Arc::new(ImageProcessorFailure::Cancelled(reason)),
                CoreErrorType::ToolCancelled,
            ),
            ImageProcessorFailure::Port(error) => {
                let code = serde_json::to_value(error.code)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default();
                let mut details = Map::new();
                details.insert(
                    "code".to_string(),
                    Value::from(format!("read_image_{code}")),
                );
                details.insert("filePath".to_string(), Value::from(file_path));
                details.insert(
                    "maxBase64Bytes".to_string(),
                    Value::from(READ_IMAGE_MAX_BASE64_BYTES as i64),
                );
                details.insert(
                    "maxDimension".to_string(),
                    Value::from(READ_IMAGE_MAX_DIMENSION),
                );
                details.insert(
                    "maxInputBytes".to_string(),
                    Value::from(READ_IMAGE_MAX_INPUT_BYTES as i64),
                );
                details.insert(
                    "maxRawBytes".to_string(),
                    Value::from(READ_IMAGE_TARGET_BYTES as i64),
                );
                details.insert(
                    "maxTokens".to_string(),
                    Value::from(READ_MAX_OUTPUT_TOKENS as i64),
                );
                details.extend(read_context(context));
                let message = error.message.clone();
                Box::new(create_core_error(
                    CoreErrorType::ToolExecutionFailed,
                    &message,
                    Some(CreateCoreErrorOptions {
                        cause: Some(Arc::new(error)),
                        context: Some(details),
                        recoverable: Some(true),
                        retryable: None,
                    }),
                ))
            }
        })?;
    let output_mime_type = supported_image_mime(&prepared.media_type).unwrap_or(mime_type);
    let strategy = serde_json::to_value(prepared.strategy)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string));

    Ok(ReadImageOutput {
        base64: base64_encode(&prepared.data),
        mime_type: output_mime_type,
        original_size: read.size_bytes,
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
    })
}

/// `inferImageMimeFromPath(path)`: by the lower-cased extension.
pub fn infer_image_mime_from_path(path: &str) -> Option<ReadImageMimeType> {
    let lower = path.to_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        return Some(ReadImageMimeType::Jpeg);
    }
    if lower.ends_with(".png") {
        return Some(ReadImageMimeType::Png);
    }
    if lower.ends_with(".gif") {
        return Some(ReadImageMimeType::Gif);
    }
    if lower.ends_with(".webp") {
        return Some(ReadImageMimeType::Webp);
    }
    None
}

/// `isSupportedImageMime(value)`, returning the narrowed value.
fn supported_image_mime(value: &str) -> Option<ReadImageMimeType> {
    match value {
        "image/jpeg" => Some(ReadImageMimeType::Jpeg),
        "image/png" => Some(ReadImageMimeType::Png),
        "image/gif" => Some(ReadImageMimeType::Gif),
        "image/webp" => Some(ReadImageMimeType::Webp),
        _ => None,
    }
}

/// `createToolTrace(context)`: built from the call's ids, as in the original.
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
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::interfaces::image_processor_port::{
        ImageCompressionStrategy, ImagePrepareForModelResult, ImageProcessorErrorCode,
        ImageProcessorErrorDetails, ImageProcessorPort, ImageResizeRequest, ImageResizeResult,
        create_image_processor_error,
    };
    use zc_rt::CancelToken;

    use super::*;
    use crate::tool::handlers::read_video::tests::{Files, context, error_json};

    struct Processor {
        result: Option<ImagePrepareForModelResult>,
        seen: Mutex<Vec<Value>>,
    }

    impl ImageProcessorPort for Processor {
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
            self.seen.lock().unwrap().push(json!({
                "data": request.data, "maxBase64Bytes": request.max_base64_bytes,
                "maxDimension": request.max_dimension, "maxRawBytes": request.max_raw_bytes,
                "maxTokens": request.max_tokens, "mediaType": request.media_type,
                "tokenToBase64CharRatio": request.token_to_base64_char_ratio,
                "trace": request.trace
            }));
            self.result.clone().ok_or_else(|| {
                create_image_processor_error(ImageProcessorErrorDetails {
                    code: ImageProcessorErrorCode::TooLarge,
                    message: "img too big".to_string(),
                    cause: None,
                })
                .into()
            })
        }
    }

    fn prepared(media_type: &str) -> ImagePrepareForModelResult {
        ImagePrepareForModelResult {
            data: vec![1, 2, 3],
            media_type: media_type.to_string(),
            original_width: Some(4000),
            original_height: Some(3000),
            width: Some(2000),
            height: Some(1500),
            resized: true,
            compressed: true,
            original_size_bytes: 3,
            strategy: ImageCompressionStrategy::Resized,
            transformed_size_bytes: 3,
        }
    }

    fn image_context(
        files: Arc<Files>,
        result: Option<ImagePrepareForModelResult>,
    ) -> (ToolExecutionContext, Arc<Processor>) {
        let processor = Arc::new(Processor {
            result,
            seen: Mutex::new(Vec::new()),
        });
        let mut context = context(Some(files));
        context.image_processor_port = Some(processor.clone());
        (context, processor)
    }

    /// lanes/t7/readers_probe.ts, lines `iOk` to `infer`.
    #[test]
    fn the_image_reader_matches_the_original() {
        let files = Files::new(&[9, 9], None);
        let (ok_context, processor) = image_context(files.clone(), Some(prepared("image/webp")));
        let ok = read_image_file("/a.png", ReadImageMimeType::Png, &ok_context).unwrap();
        assert_eq!(
            serde_json::to_value(ok).unwrap(),
            json!({"base64":"AQID","mimeType":"image/webp","originalSize":2,"transformedSize":3,"resized":true,"compressed":true,"compressionStrategy":"resized","dimensions":{"originalWidth":4000,"originalHeight":3000,"displayWidth":2000,"displayHeight":1500}})
        );
        assert_eq!(
            files.seen.lock().unwrap()[0],
            json!({"path":"/a.png","maxBytes":20971520,"trace":{"traceId":"t","sessionId":"s","turnId":"u"}})
        );
        assert_eq!(
            processor.seen.lock().unwrap()[0],
            json!({"data":[9,9],"maxBase64Bytes":5242880,"maxDimension":2000,"maxRawBytes":3932160,"maxTokens":25000,"mediaType":"image/png","tokenToBase64CharRatio":0.125,"trace":{"traceId":"t","sessionId":"s","turnId":"u"}})
        );

        let (odd, _) = image_context(Files::new(&[9], None), Some(prepared("image/bmp")));
        assert_eq!(
            read_image_file("/a.png", ReadImageMimeType::Png, &odd)
                .unwrap()
                .mime_type,
            ReadImageMimeType::Png
        );
        let (failing, _) = image_context(Files::new(&[9], None), None);
        assert_eq!(
            error_json(&read_image_file("/a.png", ReadImageMimeType::Png, &failing).unwrap_err()),
            json!({"type":"tool_execution_failed","message":"img too big","context":{"code":"read_image_too_large","filePath":"/a.png","maxBase64Bytes":5242880,"maxDimension":2000,"maxInputBytes":20971520,"maxRawBytes":3932160,"maxTokens":25000,"toolCallId":"c","toolName":"Read"},"recoverable":true})
        );
        let (large, _) = image_context(
            Files::new(&[], Some(FileSystemErrorCode::TooLarge)),
            Some(prepared("image/png")),
        );
        assert_eq!(
            error_json(&read_image_file("/a.png", ReadImageMimeType::Png, &large).unwrap_err()),
            json!({"type":"tool_execution_failed","message":"fs too_large","context":{"code":"read_image_input_too_large","filePath":"/a.png","maxBytes":20971520,"toolCallId":"c","toolName":"Read"},"recoverable":true})
        );
        let no_processor = context(Some(Files::new(&[9], None)));
        assert_eq!(
            error_json(
                &read_image_file("/a.png", ReadImageMimeType::Png, &no_processor).unwrap_err()
            ),
            json!({"type":"configuration_error","message":"ImageProcessorPort is not configured for image Read","context":{"toolCallId":"c","toolName":"Read"},"recoverable":false})
        );
        let inferred: Vec<Value> = ["/A.JPG", "/b.jpeg", "/c.png", "/d.gif", "/e.WebP", "/f.bmp"]
            .iter()
            .map(|path| serde_json::to_value(infer_image_mime_from_path(path)).unwrap())
            .collect();
        assert_eq!(
            Value::Array(inferred),
            json!([
                "image/jpeg",
                "image/jpeg",
                "image/png",
                "image/gif",
                "image/webp",
                null
            ])
        );
    }
}
