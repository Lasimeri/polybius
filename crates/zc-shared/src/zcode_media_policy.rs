//! Port of `packages/shared/src/zcode-media-policy.ts`: the global media limits and the error
//! codes of the media budget.
//!
//! Differences from the TypeScript: `VIDEO_INPUT_MAX_BYTES` is a `usize` (a byte count; the
//! protocol limits table widens it to `u64`).

/// The global raw byte limit of one video input that ZCode accepts.
pub const VIDEO_INPUT_MAX_BYTES: usize = 30 * 1024 * 1024;

/// The error code for a current image that exceeds the media budget.
pub const MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE_ERROR_CODE: &str =
    "MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE";
/// The error code for a current video that exceeds the media budget.
pub const MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE_ERROR_CODE: &str =
    "MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE";

/// The error code for a current attachment that exceeds the media budget.
pub const MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE: &str =
    "MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_video_limit_is_thirty_mebibytes() {
        assert_eq!(VIDEO_INPUT_MAX_BYTES, 31_457_280);
    }

    #[test]
    fn the_error_codes_are_the_wire_strings() {
        let codes = [
            MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE_ERROR_CODE,
            MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE_ERROR_CODE,
            MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE,
        ];
        assert_eq!(
            codes,
            [
                "MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE",
                "MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE",
                "MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE",
            ]
        );
    }
}
