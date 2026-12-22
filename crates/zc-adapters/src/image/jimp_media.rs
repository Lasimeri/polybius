//! Port of `apps/zcode-cli/packages/adapters/src/image/jimp-media.ts` (49 lines): media type
//! normalization, the output type an encoder may write (Jimp's BMP, GIF, JPEG, PNG and TIFF),
//! and the abort check.
//!
//! Difference: `throwIfAborted` throws a plain `Error`; here it is `PortError::Failed` with the
//! same message.

use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;

pub use zc_contracts::model::image_media::detect_image_media_type;

/// `JimpMime.png`.
const JIMP_PNG: &str = "image/png";

/// `JimpOutputMime`: the types Jimp can encode.
const JIMP_OUTPUT_MIMES: [&str; 5] = [
    "image/bmp",
    "image/gif",
    "image/jpeg",
    "image/png",
    "image/tiff",
];

/// `normalizeMediaType`: lowercase, `image/jpg` as `image/jpeg`; anything but JPEG, PNG, GIF
/// and WebP is PNG.
pub fn normalize_media_type(value: &str) -> String {
    let lower = value.to_lowercase();
    if lower == "image/jpg" {
        return "image/jpeg".to_string();
    }
    if matches!(
        lower.as_str(),
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    ) {
        return lower;
    }
    JIMP_PNG.to_string()
}

/// `jimpOutputMediaType`: the requested type when Jimp can encode it, else the detected one,
/// else PNG.
pub fn jimp_output_media_type(requested: &str, detected: Option<&str>) -> String {
    if is_jimp_output_mime(requested) {
        return requested.to_string();
    }
    match detected {
        Some(detected) if is_jimp_output_mime(detected) => detected.to_string(),
        _ => JIMP_PNG.to_string(),
    }
}

/// `throwIfAborted`.
pub fn throw_if_aborted(cancel: &CancelToken) -> Result<(), PortError> {
    if cancel.is_cancelled() {
        return Err(PortError::failed("Image resize was cancelled"));
    }
    Ok(())
}

/// `isJimpOutputMime` (exact, case-sensitive).
fn is_jimp_output_mime(value: &str) -> bool {
    JIMP_OUTPUT_MIMES.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t20/image_small_probe.out");

    #[test]
    fn media_types_equal_the_original() {
        let mut count = 0;
        for row in PROBE.lines() {
            let f: Vec<&str> = row.split('\t').collect();
            match f[0] {
                "normalize" => assert_eq!(normalize_media_type(f[1]), f[2], "{row}"),
                "output" => {
                    let detected = (f[2] != "-").then_some(f[2]);
                    assert_eq!(jimp_output_media_type(f[1], detected), f[3], "{row}");
                }
                _ => continue,
            }
            count += 1;
        }
        assert!(count > 0);
        let cancel = CancelToken::new();
        assert!(throw_if_aborted(&cancel).is_ok());
        cancel.cancel(zc_rt::CancelReason::User);
        assert_eq!(
            throw_if_aborted(&cancel),
            Err(PortError::failed("Image resize was cancelled"))
        );
    }
}
