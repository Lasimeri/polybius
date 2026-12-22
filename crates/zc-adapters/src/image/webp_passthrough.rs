//! Port of `apps/zcode-cli/packages/adapters/src/image/webp-passthrough.ts` (29 lines): a WebP
//! image is passed through unchanged when it fits the budget; the adapter cannot transcode
//! WebP, so one that does not fit is `unsupported`.

use zc_contracts::interfaces::image_processor_port::{
    ImageCompressionStrategy, ImagePrepareForModelRequest, ImagePrepareForModelResult,
    ImageProcessorErrorCode, ImageProcessorErrorDetails, ImageProcessorPortError,
    create_image_processor_error,
};

use super::image_budget::{create_image_budget, fits_image_budget};

/// `prepareWebpPassthrough`.
pub fn prepare_webp_passthrough(
    input: &[u8],
    request: &ImagePrepareForModelRequest,
) -> Result<ImagePrepareForModelResult, ImageProcessorPortError> {
    let budget = create_image_budget(request);
    if !fits_image_budget(input, &budget) {
        return Err(create_image_processor_error(ImageProcessorErrorDetails {
            code: ImageProcessorErrorCode::Unsupported,
            message: "WebP image exceeds the model image budget and the current image adapter \
                      cannot transcode WebP"
                .to_string(),
            cause: None,
        }));
    }
    let size = i64::try_from(input.len()).unwrap_or(i64::MAX);
    Ok(ImagePrepareForModelResult {
        data: input.to_vec(),
        media_type: "image/webp".to_string(),
        original_width: None,
        original_height: None,
        width: None,
        height: None,
        resized: false,
        compressed: false,
        original_size_bytes: size,
        strategy: ImageCompressionStrategy::Original,
        transformed_size_bytes: size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t20/image_small_probe.out");

    #[test]
    fn passthrough_equals_the_original() {
        let rows: Vec<&str> = PROBE.lines().filter(|l| l.starts_with("webp\t")).collect();
        assert!(!rows.is_empty());
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            let len: usize = f[1].parse().unwrap();
            let request = ImagePrepareForModelRequest {
                data: Vec::new(),
                media_type: "image/webp".into(),
                max_dimension: 10,
                trace: None,
                max_base64_bytes: f[2].parse().unwrap(),
                max_raw_bytes: f[3].parse().unwrap(),
                max_tokens: None,
                token_to_base64_char_ratio: None,
            };
            let out = match prepare_webp_passthrough(&vec![7; len], &request) {
                Ok(r) => format!(
                    "ok {} {} {} {} {}",
                    r.media_type,
                    r.original_size_bytes,
                    r.transformed_size_bytes,
                    serde_json::to_value(r.strategy).unwrap().as_str().unwrap(),
                    r.resized || r.compressed
                ),
                Err(e) => format!("error {}", e.message),
            };
            assert_eq!(out, f[4], "{row}");
        }
    }
}
