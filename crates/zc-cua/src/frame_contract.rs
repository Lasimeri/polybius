//! Port of `packages/zcode-cua/frame-contract.js` (with the types of `frame-contract.d.ts`): the
//! Computer Use frame contract.
//!
//! Computer Use is a placeholder in this build, exactly as in the TypeScript package: the three
//! constants are real, every predicate answers `false`, every parser and finder answers `None`,
//! and `preserve_official_cua_frame_result` returns its argument. The structs are the shapes
//! the declaration file gives to the `Some` cases; nothing in this build creates one.
//!
//! Differences from the TypeScript: `preserveOfficialCuaFrameResult` is `async` there and a
//! plain function here (this port has no async runtime); its TypeScript bound
//! `T extends { content?: unknown; isError?: boolean }` is not repeated because the function
//! never looks inside `T`; `unknown` parameters are `serde_json::Value`.

use serde_json::Value;

/// The `_meta` key under which an official frame result carries its integrity record.
pub const OFFICIAL_CUA_FRAME_INTEGRITY_META_KEY: &str = "zcode.cua/official-frame-integrity-v1";

/// The model content protection tag of an official frame.
pub const OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION: &str = "official_cua_frame_v1";

/// The largest image, in bytes, that is inlined as base64 (200 KiB).
pub const OFFICIAL_CUA_IMAGE_INLINE_BASE64_BYTES: usize = 200 * 1024;

/// A parsed official image reference (`{ authority: string }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialCuaImageRef {
    /// The authority of the reference.
    pub authority: String,
}

/// The identity of a raster envelope (`{ algorithm: string }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterEnvelopeIdentity {
    /// The identity algorithm.
    pub algorithm: String,
}

/// The attestation of an official frame (`OfficialCuaFrameAttestation`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialCuaFrameAttestation {
    /// The kind of frame that was attested.
    pub kind: String,
}

/// An image content block and the image reference block that belongs to it
/// (`OfficialCuaFrameContentPair`).
#[derive(Debug, Clone, PartialEq)]
pub struct OfficialCuaFrameContentPair {
    /// The image content block.
    pub image: Value,
    /// The image reference content block.
    pub image_ref: Value,
    /// The index of the reference block in the content list.
    pub image_ref_index: usize,
    /// The index of the image block in the content list.
    pub image_index: usize,
}

/// Whether `text` is an official image reference. Always `false` in this build.
pub fn is_official_cua_image_ref_text(_text: &str) -> bool {
    false
}

/// Whether `text` is an official image reference that carries credentials. Always `false` in
/// this build.
pub fn contains_official_cua_image_ref_credential_text(_text: &str) -> bool {
    false
}

/// Whether `text` contains an image reference authority. Always `false` in this build.
pub fn contains_image_ref_authority(_text: &str) -> bool {
    false
}

/// Parses an official image reference. Always `None` in this build.
pub fn parse_official_cua_image_ref(_text: &str) -> Option<OfficialCuaImageRef> {
    None
}

/// Reads the identity of a raster envelope. Always `None` in this build.
pub fn read_raster_envelope_identity(_input: &Value) -> Option<RasterEnvelopeIdentity> {
    None
}

/// Returns `result` unchanged: there is no frame integrity record to preserve in this build.
pub fn preserve_official_cua_frame_result<T>(result: T, _options: Option<&Value>) -> T {
    result
}

/// Attests the frame content of a tool result. Always `None` in this build.
pub fn attest_official_cua_frame_content(
    _content: &Value,
    _expected_kind: Option<&str>,
) -> Option<OfficialCuaFrameAttestation> {
    None
}

/// Finds the image and image reference blocks of a frame. Always `None` in this build.
pub fn find_official_cua_frame_content_pair(
    _content: &Value,
) -> Option<OfficialCuaFrameContentPair> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn constants_match_the_package() {
        assert_eq!(
            OFFICIAL_CUA_FRAME_INTEGRITY_META_KEY,
            "zcode.cua/official-frame-integrity-v1"
        );
        assert_eq!(
            OFFICIAL_CUA_FRAME_MODEL_CONTENT_PROTECTION,
            "official_cua_frame_v1"
        );
        assert_eq!(OFFICIAL_CUA_IMAGE_INLINE_BASE64_BYTES, 204_800);
    }

    #[test]
    fn text_predicates_are_false_for_every_input() {
        for text in [
            "",
            "zcode-cua://image/abc",
            "authority=host",
            "token=secret\u{1F600}",
        ] {
            assert!(!is_official_cua_image_ref_text(text));
            assert!(!contains_official_cua_image_ref_credential_text(text));
            assert!(!contains_image_ref_authority(text));
            assert_eq!(parse_official_cua_image_ref(text), None);
        }
    }

    #[test]
    fn content_readers_find_nothing() {
        let content = json!([
            {"type": "image", "data": "AAAA", "mimeType": "image/png"},
            {"type": "text", "text": "ref"}
        ]);
        assert_eq!(read_raster_envelope_identity(&content), None);
        assert_eq!(read_raster_envelope_identity(&json!(null)), None);
        assert_eq!(attest_official_cua_frame_content(&content, None), None);
        assert_eq!(
            attest_official_cua_frame_content(&content, Some("frame")),
            None
        );
        assert_eq!(find_official_cua_frame_content_pair(&content), None);
    }

    #[test]
    fn preserve_returns_the_result_untouched() {
        let result = json!({"content": [], "isError": false});
        assert_eq!(
            preserve_official_cua_frame_result(result.clone(), None),
            result
        );
        assert_eq!(
            preserve_official_cua_frame_result("plain".to_string(), Some(&json!({"mode": "x"}))),
            "plain"
        );
    }
}
