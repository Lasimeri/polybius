//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-image.ts`: an image data
//! URL prepared for the model (resized and compressed by the image processor port) and the
//! media type of an image path.
//!
//! `abortSignal?` is `Option<&CancelToken>` (absent: a token that never fires).
//! `Buffer.from(data, "base64")` is `zc_libs::codec::base64_decode_lenient`, `toString("base64")`
//! is `base64_encode`.

use std::sync::OnceLock;

use zc_contracts::interfaces::image_processor_port::{
    ImagePrepareForModelRequest, ImageProcessorFailure, ImageProcessorPort,
};
use zc_contracts::interfaces::session_store_port::AttachmentImageMetadata;
use zc_contracts::tools::read::{READ_IMAGE_MAX_BASE64_BYTES, READ_IMAGE_TARGET_BYTES};
use zc_contracts::tracing::tracer::TraceContext;
use zc_libs::codec::{base64_decode_lenient, base64_encode};
use zc_regex::JsRegex;
use zc_rt::CancelToken;

use crate::runtime::types::{MAX_IMAGE_ATTACHMENT_DIMENSION, PreparedImageData};

/// The `options` of [`prepare_image_data_url`].
#[derive(Clone, Copy)]
pub struct PrepareImageDataUrlOptions<'a> {
    /// Cancels the preparation.
    pub abort_signal: Option<&'a CancelToken>,
    /// The image processor; without one the data URL is used as it is.
    pub image_processor_port: Option<&'a dyn ImageProcessorPort>,
    /// The trace.
    pub trace_context: &'a TraceContext,
}

/// `prepareImageDataUrl`: `None` for a URL without a base64 payload; the URL unchanged without
/// an image processor; otherwise the prepared image with its metadata.
pub fn prepare_image_data_url(
    data_url: &str,
    media_type: &str,
    options: PrepareImageDataUrlOptions<'_>,
) -> Result<Option<PreparedImageData>, ImageProcessorFailure> {
    let Some(base64_data) = parse_base64_data_url_payload(data_url) else {
        return Ok(None);
    };
    let Some(image_processor_port) = options.image_processor_port else {
        return Ok(Some(PreparedImageData {
            data_url: data_url.to_string(),
            media_type: media_type.to_string(),
            metadata: None,
        }));
    };

    let never = CancelToken::new();
    let prepared = image_processor_port.prepare_for_model(
        &ImagePrepareForModelRequest {
            data: base64_decode_lenient(base64_data),
            max_base64_bytes: READ_IMAGE_MAX_BASE64_BYTES as i64,
            max_dimension: i64::from(MAX_IMAGE_ATTACHMENT_DIMENSION),
            max_raw_bytes: READ_IMAGE_TARGET_BYTES as i64,
            media_type: media_type.to_string(),
            trace: Some(options.trace_context.clone()),
            max_tokens: None,
            token_to_base64_char_ratio: None,
        },
        options.abort_signal.unwrap_or(&never),
    )?;
    let resized_media_type = if prepared.media_type.is_empty() {
        media_type.to_string()
    } else {
        prepared.media_type.clone()
    };
    Ok(Some(PreparedImageData {
        data_url: format!(
            "data:{resized_media_type};base64,{}",
            base64_encode(&prepared.data)
        ),
        media_type: resized_media_type,
        metadata: Some(AttachmentImageMetadata {
            height: prepared.height,
            max_dimension: Some(i64::from(MAX_IMAGE_ATTACHMENT_DIMENSION)),
            original_height: prepared.original_height,
            original_width: prepared.original_width,
            resized: Some(prepared.resized),
            transformed_size_bytes: Some(prepared.transformed_size_bytes),
            width: prepared.width,
        }),
    }))
}

/// `parseBase64DataUrlPayload`: the non-empty payload of a `data:<type>;base64,` URL.
fn parse_base64_data_url_payload(data_url: &str) -> Option<&str> {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        JsRegex::new(r"^data:([^;,]+);base64,(.*)$", "i")
            .expect("the image data URL pattern is a valid regular expression")
    });
    let captures = pattern.captures(data_url)?;
    let data = captures.get(2)?.as_str();
    if data.is_empty() { None } else { Some(data) }
}

/// `inferImageMimeFromPath`: JPEG, GIF or WebP by extension, PNG otherwise.
pub fn infer_image_mime_from_path(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        return "image/jpeg";
    }
    if lower.ends_with(".gif") {
        return "image/gif";
    }
    if lower.ends_with(".webp") {
        return "image/webp";
    }
    "image/png"
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn mime_from_path() {
        let cases = [
            ("a.JPG", "image/jpeg"),
            ("b.jpeg", "image/jpeg"),
            ("c.gif", "image/gif"),
            ("d.WebP", "image/webp"),
            ("e.bmp", "image/png"),
            ("f", "image/png"),
        ];
        for (path, expected) in cases {
            assert_eq!(infer_image_mime_from_path(path), expected, "{path}");
        }
    }

    #[test]
    fn without_a_processor_the_url_is_kept() {
        let trace = TraceContext::new("t");
        let options = PrepareImageDataUrlOptions {
            abort_signal: None,
            image_processor_port: None,
            trace_context: &trace,
        };
        assert_eq!(
            prepare_image_data_url("data:image/png;base64,aGk=", "image/png", options).unwrap(),
            Some(PreparedImageData {
                data_url: "data:image/png;base64,aGk=".to_string(),
                media_type: "image/png".to_string(),
                metadata: None,
            })
        );
        assert_eq!(
            prepare_image_data_url("data:image/png;base64,", "image/png", options).unwrap(),
            None
        );
        assert_eq!(
            prepare_image_data_url("data:image/png,aGk=", "image/png", options).unwrap(),
            None
        );
    }
}
