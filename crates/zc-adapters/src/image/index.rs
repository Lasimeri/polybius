//! Port of `apps/zcode-cli/packages/adapters/src/image/index.ts` (80 lines): the
//! `ImageProcessorPort` a host constructs with [`create_jimp_image_processor_adapter`].
//! `resizeToFit` is `zc_libs::image::resize_to_fit_with`; `prepareForModel` is
//! [`prepare_jimp_image_for_model`]. Checked by lanes/t20/jimp_compression_probe.ts (rows
//! `resize`).
//!
//! Differences:
//! - Codecs as in jimp_compression.rs: re-encoded bytes differ from Jimp's; media type,
//!   dimensions and the `resized` flag are equal on every probe row.
//! - The original's `resizeToFit` throws plain `Error`s; the port here can only fail with an
//!   `ImageProcessorPortError` or a cancellation, so a bad `maxDimension` is code
//!   `invalid_request` (same message) and undecodable data is code `processing_failed` with the
//!   message "Unable to decode image data" (the original: "Could not find MIME for Buffer",
//!   Jimp's text, no code).
//! - Cancellation answers `ImageProcessorFailure::Cancelled`.

use zc_contracts::interfaces::image_processor_port::{
    ImagePrepareForModelRequest, ImagePrepareForModelResult, ImageProcessorFailure,
    ImageProcessorPort, ImageResizeRequest, ImageResizeResult,
};
use zc_libs::image::{ResizeRequest, resize_to_fit_with};
use zc_rt::CancelToken;

use super::jimp_compression::image_failure;
pub use super::jimp_compression::prepare_jimp_image_for_model;

/// `createJimpImageProcessorAdapter()`.
pub fn create_jimp_image_processor_adapter() -> JimpImageProcessorAdapter {
    JimpImageProcessorAdapter
}

/// `JimpImageProcessorAdapter`: no state.
#[derive(Debug, Clone, Copy, Default)]
pub struct JimpImageProcessorAdapter;

impl ImageProcessorPort for JimpImageProcessorAdapter {
    fn resize_to_fit(
        &self,
        request: &ImageResizeRequest,
        cancel: &CancelToken,
    ) -> Result<ImageResizeResult, ImageProcessorFailure> {
        let out = resize_to_fit_with(
            &ResizeRequest {
                data: &request.data,
                media_type: &request.media_type,
                max_dimension: request.max_dimension as f64,
            },
            cancel,
        )
        .map_err(image_failure)?;
        Ok(ImageResizeResult {
            data: out.data,
            media_type: out.media_type,
            original_width: out.original_width.map(i64::from),
            original_height: out.original_height.map(i64::from),
            width: out.width.map(i64::from),
            height: out.height.map(i64::from),
            resized: out.resized,
        })
    }

    fn prepare_for_model(
        &self,
        request: &ImagePrepareForModelRequest,
        cancel: &CancelToken,
    ) -> Result<ImagePrepareForModelResult, ImageProcessorFailure> {
        prepare_jimp_image_for_model(request, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::super::jimp_compression::tests::{PROBE, failure_row, fixture};
    use super::*;

    fn opt(value: Option<i64>) -> String {
        value.map_or("-".into(), |v| v.to_string())
    }

    #[test]
    fn resize_equals_the_original() {
        let adapter = create_jimp_image_processor_adapter();
        let rows: Vec<&str> = PROBE
            .lines()
            .filter(|l| l.starts_with("resize\t"))
            .collect();
        assert_eq!(rows.len(), 8);
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            let input = fixture(f[2]);
            let request = ImageResizeRequest {
                data: input.to_vec(),
                media_type: f[3].into(),
                max_dimension: f[4].parse().unwrap(),
                trace: None,
            };
            let mut expected = f[5..].join("\t");
            // Deviations named in the header: the plain Errors of the original get codes here.
            match f[1] {
                "bad-dim" => expected = expected.replace("err\t-", "err\tinvalid_request"),
                "garbage" => {
                    expected = "err\tprocessing_failed\tUnable to decode image data".into();
                }
                _ => {}
            }
            let got = match adapter.resize_to_fit(&request, &CancelToken::new()) {
                Ok(r) => format!(
                    "ok\t{}\t{}x{}\t{}x{}\t{}\t{}",
                    r.media_type,
                    opt(r.width),
                    opt(r.height),
                    opt(r.original_width),
                    opt(r.original_height),
                    r.resized,
                    if r.data == input { "same" } else { "new" }
                ),
                Err(failure) => failure_row(failure),
            };
            assert_eq!(got, expected, "{row}");
        }
    }

    #[test]
    fn prepare_goes_through_the_ladder() {
        let adapter = create_jimp_image_processor_adapter();
        let request = ImagePrepareForModelRequest {
            data: fixture("noise64.png").to_vec(),
            media_type: "image/png".into(),
            max_dimension: 2048,
            trace: None,
            max_raw_bytes: 10_000_000,
            max_base64_bytes: 10_000_000,
            max_tokens: None,
            token_to_base64_char_ratio: None,
        };
        let r = adapter
            .prepare_for_model(&request, &CancelToken::new())
            .unwrap();
        assert_eq!(r.data, fixture("noise64.png"));
    }
}
