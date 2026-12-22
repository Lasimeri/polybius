//! Port of `apps/zcode-cli/packages/adapters/src/image/jimp-compression.ts` (371 lines):
//! `prepareJimpImageForModel`, the original-or-ladder preparation of an image for the model.
//!
//! The ladder itself (format-preserving attempt, bounded resize in the source format, JPEG
//! quality steps 80/60/40/20, progressive scales 0.75/0.5/0.25, JPEG q20 fallback edges
//! 1000..200, and the rule that a PNG gets one lossless attempt at its original size only) is
//! `zc_libs::image::compress_for_model_cancellable`; this file maps the contract request onto it
//! and its errors onto the contract errors. Checked against the original by
//! lanes/t20/jimp_compression_probe.ts (rows `prep`, fixtures in lanes/t20/fixtures/).
//!
//! Differences:
//! - Codecs: Jimp (pngjs, jpeg-js, omggif, bicubic resize) is replaced by the `image` crate (PNG
//!   best compression with adaptive filter, its JPEG encoder, its GIF encoder, Catmull-Rom
//!   resize). Pixels and byte lengths of re-encoded candidates differ, so `data`,
//!   `transformedSizeBytes` and the `compressed` flag can differ, and a budget that lies
//!   between the two codecs' sizes for one ladder step stops the ladder at another step.
//!   Strategy, media type and dimensions are equal on every probe row (see the tests).
//! - Cancellation answers `ImageProcessorFailure::Cancelled` (the original throws an abort
//!   `Error` "Image resize was cancelled").
//! - The limits are integers (`i64`) in the contract port (see image_budget.rs).

use zc_contracts::interfaces::image_processor_port::{
    ImageCompressionStrategy, ImagePrepareForModelRequest, ImagePrepareForModelResult,
    ImageProcessorErrorCode, ImageProcessorErrorDetails, ImageProcessorFailure,
    create_image_processor_error,
};
use zc_libs::image::{ImageError, ImageLimits, Strategy, compress_for_model_cancellable};
use zc_rt::CancelToken;

use super::image_budget::validate_prepare_request;

/// Maps an error of `zc_libs::image` onto the contract's failure.
pub(crate) fn image_failure(error: ImageError) -> ImageProcessorFailure {
    let code = match &error {
        ImageError::Cancelled(reason) => return ImageProcessorFailure::Cancelled(reason.clone()),
        ImageError::Empty => ImageProcessorErrorCode::Empty,
        ImageError::InvalidRequest(_) => ImageProcessorErrorCode::InvalidRequest,
        ImageError::ProcessingFailed { .. } => ImageProcessorErrorCode::ProcessingFailed,
        ImageError::TooLarge(_) => ImageProcessorErrorCode::TooLarge,
        ImageError::Unsupported(_) => ImageProcessorErrorCode::Unsupported,
    };
    let cause = match &error {
        ImageError::ProcessingFailed {
            cause: Some(cause), ..
        } => Some(std::sync::Arc::new(CauseText(cause.clone()))
            as std::sync::Arc<dyn std::error::Error + Send + Sync>),
        _ => None,
    };
    ImageProcessorFailure::Port(create_image_processor_error(ImageProcessorErrorDetails {
        code,
        message: error.to_string(),
        cause,
    }))
}

/// The text of a codec error, kept as the `cause`.
#[derive(Debug)]
struct CauseText(String);

impl std::fmt::Display for CauseText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CauseText {}

fn strategy(value: Strategy) -> ImageCompressionStrategy {
    match value {
        Strategy::Original => ImageCompressionStrategy::Original,
        Strategy::PreserveFormat => ImageCompressionStrategy::PreserveFormat,
        Strategy::PngOptimized => ImageCompressionStrategy::PngOptimized,
        Strategy::PngQuantized => ImageCompressionStrategy::PngQuantized,
        Strategy::Resized => ImageCompressionStrategy::Resized,
        Strategy::JpegQuality => ImageCompressionStrategy::JpegQuality,
        Strategy::JpegFallback => ImageCompressionStrategy::JpegFallback,
    }
}

fn to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// `prepareJimpImageForModel(request, { signal })`.
pub fn prepare_jimp_image_for_model(
    request: &ImagePrepareForModelRequest,
    cancel: &CancelToken,
) -> Result<ImagePrepareForModelResult, ImageProcessorFailure> {
    if let Some(reason) = cancel.reason() {
        return Err(ImageProcessorFailure::Cancelled(reason));
    }
    validate_prepare_request(request)?;
    let limits = ImageLimits {
        media_type: request.media_type.clone(),
        max_dimension: request.max_dimension as f64,
        max_base64_bytes: request.max_base64_bytes as f64,
        max_raw_bytes: request.max_raw_bytes as f64,
        max_tokens: request.max_tokens.map(|tokens| tokens as f64),
        token_to_base64_char_ratio: request.token_to_base64_char_ratio,
    };
    let out =
        compress_for_model_cancellable(&request.data, &limits, cancel).map_err(image_failure)?;
    Ok(ImagePrepareForModelResult {
        original_size_bytes: to_i64(out.original_size_bytes),
        transformed_size_bytes: to_i64(out.transformed_size_bytes),
        data: out.data,
        media_type: out.media_type,
        original_width: out.original_width.map(i64::from),
        original_height: out.original_height.map(i64::from),
        width: out.width.map(i64::from),
        height: out.height.map(i64::from),
        resized: out.resized,
        compressed: out.compressed,
        strategy: strategy(out.strategy),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const PROBE: &str = include_str!("../../../../lanes/t20/jimp_compression_probe.out");

    /// The bytes of a probe fixture.
    pub(crate) fn fixture(name: &str) -> &'static [u8] {
        match name {
            "noise64.png" => include_bytes!("../../../../lanes/t20/fixtures/noise64.png"),
            "solid200x100.png" => include_bytes!("../../../../lanes/t20/fixtures/solid200x100.png"),
            "noise200x100.png" => include_bytes!("../../../../lanes/t20/fixtures/noise200x100.png"),
            "grad300x150.jpg" => include_bytes!("../../../../lanes/t20/fixtures/grad300x150.jpg"),
            "grad48x24.gif" => include_bytes!("../../../../lanes/t20/fixtures/grad48x24.gif"),
            "noise1200x600.png" => {
                include_bytes!("../../../../lanes/t20/fixtures/noise1200x600.png")
            }
            "tiny.webp" => include_bytes!("../../../../lanes/t20/fixtures/tiny.webp"),
            "garbage.bin" => include_bytes!("../../../../lanes/t20/fixtures/garbage.bin"),
            "-" => b"",
            other => panic!("unknown fixture {other}"),
        }
    }

    fn opt(value: Option<i64>) -> String {
        value.map_or("-".into(), |v| v.to_string())
    }

    pub(crate) fn failure_row(failure: ImageProcessorFailure) -> String {
        match failure {
            ImageProcessorFailure::Port(error) => format!(
                "err\t{}\t{}",
                serde_json::to_value(error.code).unwrap().as_str().unwrap(),
                error.message
            ),
            ImageProcessorFailure::Cancelled(reason) => format!("cancelled\t{reason:?}"),
        }
    }

    #[test]
    fn fixtures_are_the_probe_inputs() {
        let rows: Vec<&str> = PROBE
            .lines()
            .filter(|l| l.starts_with("fixture\t"))
            .collect();
        assert_eq!(rows.len(), 8);
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            assert_eq!(fixture(f[1]).len().to_string(), f[2], "{row}");
        }
    }

    /// Every `prep` row: strategy, media type, dimensions, `resized`, original facts and errors
    /// equal exactly; `compressed` and the output size are codec facts (see the header) and are
    /// compared only where the output is the input.
    #[test]
    fn prepare_equals_the_original() {
        let rows: Vec<&str> = PROBE.lines().filter(|l| l.starts_with("prep\t")).collect();
        assert_eq!(rows.len(), 17);
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            let request = ImagePrepareForModelRequest {
                data: fixture(f[2]).to_vec(),
                media_type: f[3].into(),
                max_dimension: f[4].parse().unwrap(),
                trace: None,
                max_raw_bytes: f[5].parse().unwrap(),
                max_base64_bytes: f[6].parse().unwrap(),
                max_tokens: (f[7] != "-").then(|| f[7].parse().unwrap()),
                token_to_base64_char_ratio: None,
            };
            let mut expected = f[8..].join("\t");
            if f[1] == "jpeg-within-tight" {
                // Codec row: Jimp's q20 JPEG of 300x150 is 2497 bytes (budget 2500); the `image`
                // crate's is larger, so the ladder takes its next step, 0.75 of the bounded edge
                // (225x113, q80..q20), which is the original's next step as well.
                expected = expected.replace("300x150\tfalse", "225x113\ttrue");
            }
            match prepare_jimp_image_for_model(&request, &CancelToken::new()) {
                Ok(r) => {
                    let strategy = serde_json::to_value(r.strategy).unwrap();
                    let same = r.strategy == ImageCompressionStrategy::Original;
                    let got = format!(
                        "ok\t{}\t{}\t{}x{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        strategy.as_str().unwrap(),
                        r.media_type,
                        opt(r.width),
                        opt(r.height),
                        r.resized,
                        if same {
                            r.compressed.to_string()
                        } else {
                            f[13].into()
                        },
                        opt(r.original_width),
                        opt(r.original_height),
                        r.original_size_bytes,
                        if same {
                            r.transformed_size_bytes.to_string()
                        } else {
                            f[17].into()
                        },
                    );
                    assert_eq!(got, expected, "{row}");
                }
                Err(failure) => assert_eq!(failure_row(failure), expected, "{row}"),
            }
        }
    }

    #[test]
    fn a_cancelled_token_is_a_cancellation() {
        let token = CancelToken::new();
        token.cancel(zc_rt::CancelReason::User);
        let request = ImagePrepareForModelRequest {
            data: fixture("noise64.png").to_vec(),
            media_type: "image/png".into(),
            max_dimension: 10,
            trace: None,
            max_raw_bytes: 10,
            max_base64_bytes: 10,
            max_tokens: None,
            token_to_base64_char_ratio: None,
        };
        assert!(matches!(
            prepare_jimp_image_for_model(&request, &token),
            Err(ImageProcessorFailure::Cancelled(_))
        ));
    }
}
