//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/image-processor.port.ts`: resizing
//! and compressing images for the model.
//!
//! Differences from the TypeScript:
//! - `cause?: unknown` is an optional shared `dyn Error`.
//! - The port's methods fail with [`ImageProcessorFailure`]: the [`ImageProcessorPortError`]
//!   the implementations reject with, or the cancellation that rejects them in the TypeScript
//!   with an abort error (the error codes have no `cancelled`).

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::{CancelReason, CancelToken};

use crate::tracing::tracer::TraceContext;

/// An image to fit into a square of `max_dimension` pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageResizeRequest {
    pub data: Vec<u8>,
    pub media_type: String,
    pub max_dimension: i64,
    pub trace: Option<TraceContext>,
}

/// The resized image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageResizeResult {
    pub data: Vec<u8>,
    pub media_type: String,
    pub original_width: Option<i64>,
    pub original_height: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub resized: bool,
}

/// Why image processing failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageProcessorErrorCode {
    /// `"empty"`
    #[serde(rename = "empty")]
    Empty,
    /// `"invalid_request"`
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    /// `"processing_failed"`
    #[serde(rename = "processing_failed")]
    ProcessingFailed,
    /// `"too_large"`
    #[serde(rename = "too_large")]
    TooLarge,
    /// `"unsupported"`
    #[serde(rename = "unsupported")]
    Unsupported,
}

/// What [`create_image_processor_error`] builds an error from.
#[derive(Debug, Clone)]
pub struct ImageProcessorErrorDetails {
    pub code: ImageProcessorErrorCode,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

/// `class ImageProcessorPortError extends Error` (`name` is `ImageProcessorPortError`).
#[derive(Debug, Clone)]
pub struct ImageProcessorPortError {
    pub code: ImageProcessorErrorCode,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

impl ImageProcessorPortError {
    /// The error class name.
    pub const NAME: &'static str = "ImageProcessorPortError";

    pub fn new(details: ImageProcessorErrorDetails) -> ImageProcessorPortError {
        ImageProcessorPortError {
            code: details.code,
            message: details.message,
            cause: details.cause,
        }
    }
}

impl fmt::Display for ImageProcessorPortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for ImageProcessorPortError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn Error + 'static))
    }
}

/// `createImageProcessorError(details)`.
pub fn create_image_processor_error(
    details: ImageProcessorErrorDetails,
) -> ImageProcessorPortError {
    ImageProcessorPortError::new(details)
}

/// `isImageProcessorPortError(error)`.
pub fn is_image_processor_port_error(error: &(dyn Error + 'static)) -> bool {
    error.downcast_ref::<ImageProcessorPortError>().is_some()
        || error
            .downcast_ref::<ImageProcessorFailure>()
            .is_some_and(|failure| matches!(failure, ImageProcessorFailure::Port(_)))
}

/// How an image was made to fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageCompressionStrategy {
    /// `"original"`
    #[serde(rename = "original")]
    Original,
    /// `"preserve-format"`
    #[serde(rename = "preserve-format")]
    PreserveFormat,
    /// `"png-optimized"`
    #[serde(rename = "png-optimized")]
    PngOptimized,
    /// `"png-quantized"`
    #[serde(rename = "png-quantized")]
    PngQuantized,
    /// `"resized"`
    #[serde(rename = "resized")]
    Resized,
    /// `"jpeg-quality"`
    #[serde(rename = "jpeg-quality")]
    JpegQuality,
    /// `"jpeg-fallback"`
    #[serde(rename = "jpeg-fallback")]
    JpegFallback,
}

/// An image to prepare for the model (extends [`ImageResizeRequest`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePrepareForModelRequest {
    pub data: Vec<u8>,
    pub media_type: String,
    pub max_dimension: i64,
    pub trace: Option<TraceContext>,
    pub max_base64_bytes: i64,
    pub max_raw_bytes: i64,
    pub max_tokens: Option<i64>,
    pub token_to_base64_char_ratio: Option<f64>,
}

/// The prepared image (extends [`ImageResizeResult`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePrepareForModelResult {
    pub data: Vec<u8>,
    pub media_type: String,
    pub original_width: Option<i64>,
    pub original_height: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub resized: bool,
    pub compressed: bool,
    pub original_size_bytes: i64,
    pub strategy: ImageCompressionStrategy,
    pub transformed_size_bytes: i64,
}

/// What the methods of [`ImageProcessorPort`] fail with.
#[derive(Debug, Clone)]
pub enum ImageProcessorFailure {
    /// The cancel token fired; never reported as a failure.
    Cancelled(CancelReason),
    /// The processing failed.
    Port(ImageProcessorPortError),
}

impl fmt::Display for ImageProcessorFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageProcessorFailure::Cancelled(reason) => write!(f, "{reason}"),
            ImageProcessorFailure::Port(error) => write!(f, "{error}"),
        }
    }
}

impl Error for ImageProcessorFailure {}

impl From<ImageProcessorPortError> for ImageProcessorFailure {
    fn from(error: ImageProcessorPortError) -> Self {
        ImageProcessorFailure::Port(error)
    }
}

impl From<CancelReason> for ImageProcessorFailure {
    fn from(reason: CancelReason) -> Self {
        ImageProcessorFailure::Cancelled(reason)
    }
}

/// The image processing boundary.
pub trait ImageProcessorPort: Send + Sync {
    fn resize_to_fit(
        &self,
        request: &ImageResizeRequest,
        cancel: &CancelToken,
    ) -> Result<ImageResizeResult, ImageProcessorFailure>;

    fn prepare_for_model(
        &self,
        request: &ImagePrepareForModelRequest,
        cancel: &CancelToken,
    ) -> Result<ImagePrepareForModelResult, ImageProcessorFailure>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_keep_code_message_and_cause() {
        let cause: Arc<dyn Error + Send + Sync> = Arc::new(std::io::Error::other("decoder"));
        let error = create_image_processor_error(ImageProcessorErrorDetails {
            code: ImageProcessorErrorCode::TooLarge,
            message: "image too large".to_string(),
            cause: Some(cause),
        });
        assert_eq!(error.code, ImageProcessorErrorCode::TooLarge);
        assert_eq!(error.to_string(), "image too large");
        assert_eq!(
            error.source().map(ToString::to_string).as_deref(),
            Some("decoder")
        );
        assert!(is_image_processor_port_error(&error));
        assert!(is_image_processor_port_error(&ImageProcessorFailure::Port(
            error
        )));
        assert!(!is_image_processor_port_error(
            &ImageProcessorFailure::Cancelled(CancelReason::User)
        ));
        assert!(!is_image_processor_port_error(&std::io::Error::other("x")));
    }
}
