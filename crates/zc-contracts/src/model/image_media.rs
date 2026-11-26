//! Port of `apps/zcode-cli/packages/contracts/src/model/image-media.ts`: image media type sniffing
//! and `data:` URL parsing.
//!
//! `Buffer.from(base64, "base64")` is reproduced for the payloads that pass the validation here
//! (alphabet `A-Z a-z 0-9 + /`, at most two `=` at the end): decoding stops at the first `=`, and
//! a lone sextet left over at the end is dropped, as Node does (`QUJDR=` decodes to `ABC`).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_regex::js_regex::JsRegex;

/// `"image/png" | "image/jpeg" | "image/gif" | "image/webp"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetectedImageMediaType {
    /// `"image/png"`
    #[serde(rename = "image/png")]
    ImagePng,
    /// `"image/jpeg"`
    #[serde(rename = "image/jpeg")]
    ImageJpeg,
    /// `"image/gif"`
    #[serde(rename = "image/gif")]
    ImageGif,
    /// `"image/webp"`
    #[serde(rename = "image/webp")]
    ImageWebp,
}

impl DetectedImageMediaType {
    /// The media type string.
    pub fn as_str(self) -> &'static str {
        match self {
            DetectedImageMediaType::ImagePng => "image/png",
            DetectedImageMediaType::ImageJpeg => "image/jpeg",
            DetectedImageMediaType::ImageGif => "image/gif",
            DetectedImageMediaType::ImageWebp => "image/webp",
        }
    }
}

/// A parsed image `data:` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedImageDataUrl {
    pub base64: String,
    pub data: Vec<u8>,
    pub data_url: String,
    pub media_type: String,
}

/// Options of [`parse_image_data_url`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParseImageDataUrlOptions {
    pub allow_whitespace: Option<bool>,
}

/// `detectImageMediaType(buffer)`: the media type of an image from its magic bytes.
pub fn detect_image_media_type(buffer: &[u8]) -> Option<DetectedImageMediaType> {
    if buffer.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return Some(DetectedImageMediaType::ImagePng);
    }
    if buffer.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(DetectedImageMediaType::ImageJpeg);
    }
    if buffer.starts_with(&[0x47, 0x49, 0x46]) {
        return Some(DetectedImageMediaType::ImageGif);
    }
    if buffer.len() >= 12
        && buffer.starts_with(&[0x52, 0x49, 0x46, 0x46])
        && buffer[8..12] == [0x57, 0x45, 0x42, 0x50]
    {
        return Some(DetectedImageMediaType::ImageWebp);
    }
    None
}

/// `parseImageDataUrl(value, options)`: the media type and decoded bytes of an image `data:` URL
/// with a base64 payload, or `None` when it is not one (or its payload is empty or invalid).
pub fn parse_image_data_url(
    value: &str,
    options: ParseImageDataUrlOptions,
) -> Option<ParsedImageDataUrl> {
    let data_url = value.trim_matches(is_js_whitespace);
    let captures = data_url_regex().captures(data_url)?;
    let raw_media_type = captures
        .get(1)
        .map(|m| m.as_str())
        .filter(|s| !s.is_empty())?;
    let raw_base64 = captures
        .get(2)
        .map(|m| m.as_str())
        .filter(|s| !s.is_empty())?;

    let allow_whitespace = options.allow_whitespace.unwrap_or(false);
    if !allow_whitespace && raw_base64.chars().any(is_js_whitespace) {
        return None;
    }
    let base64: String = if allow_whitespace {
        raw_base64
            .chars()
            .filter(|c| !is_js_whitespace(*c))
            .collect()
    } else {
        raw_base64.to_string()
    };
    if !is_valid_base64_payload(&base64) {
        return None;
    }

    let data = decode_base64(&base64);
    if data.is_empty() {
        return None;
    }

    let media_type = normalize_image_media_type(raw_media_type);
    Some(ParsedImageDataUrl {
        data_url: format!("data:{media_type};base64,{base64}"),
        base64,
        data,
        media_type,
    })
}

/// `normalizeImageMediaType(value)`: lower case, with `image/jpg` corrected to `image/jpeg`.
pub fn normalize_image_media_type(value: &str) -> String {
    let lower = value.to_lowercase();
    if lower == "image/jpg" {
        "image/jpeg".to_string()
    } else {
        lower
    }
}

/// `value.length % 4 !== 1 && /^[A-Za-z0-9+/]+={0,2}$/.test(value)`.
fn is_valid_base64_payload(value: &str) -> bool {
    let body = value.trim_end_matches('=');
    value.len() % 4 != 1
        && !body.is_empty()
        && value.len() - body.len() <= 2
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

/// `/^data:(image\/[a-z0-9.+_-]+);base64,([\s\S]+)$/i`. JavaScript's `i` without `u` never maps a
/// code unit >= 128 to one below 128, so `"\u{212a}"` (KELVIN SIGN) does not match `k`; zc-regex
/// applies the same rule (lanes/r1/API.md).
fn data_url_regex() -> &'static JsRegex {
    static REGEX: OnceLock<JsRegex> = OnceLock::new();
    REGEX.get_or_init(|| {
        JsRegex::new(r"^data:(image\/[a-z0-9.+_-]+);base64,([\s\S]+)$", "i")
            .expect("the data URL regex is valid")
    })
}

/// Decodes a payload that passed [`is_valid_base64_payload`] the way `Buffer.from(_, "base64")`
/// does: up to the first `=`, four characters to three bytes, a trailing pair to one byte, a
/// trailing triple to two bytes and a trailing single character to nothing.
fn decode_base64(value: &str) -> Vec<u8> {
    fn sextet(b: u8) -> u32 {
        match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a') + 26,
            b'0'..=b'9' => u32::from(b - b'0') + 52,
            b'+' => 62,
            _ => 63,
        }
    }
    let body = value.split('=').next().unwrap_or("").as_bytes();
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for chunk in body.chunks(4) {
        let bits = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (at, &b)| acc | sextet(b) << (18 - 6 * at));
        let bytes = bits.to_be_bytes();
        let produced = match chunk.len() {
            4 => 3,
            3 => 2,
            2 => 1,
            _ => 0,
        };
        out.extend_from_slice(&bytes[1..1 + produced]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_1X1_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/p9sAAAAASUVORK5CYII=";

    #[test]
    fn parses_an_image_data_url() {
        let parsed = parse_image_data_url(
            &format!("data:image/png;base64,{PNG_1X1_BASE64}"),
            ParseImageDataUrlOptions::default(),
        )
        .expect("parses");
        assert_eq!(parsed.media_type, "image/png");
        assert!(!parsed.data.is_empty());
        assert_eq!(
            detect_image_media_type(&parsed.data),
            Some(DetectedImageMediaType::ImagePng)
        );
    }

    /// Rows printed by `lanes/o5/probe-ip.ts` (Node 26 and Bun agree): input, allowWhitespace,
    /// `None` or (base64, data, dataUrl, mediaType).
    #[test]
    fn matches_node_on_edge_inputs() {
        type Row = (
            &'static str,
            bool,
            Option<(&'static str, &'static [u8], &'static str)>,
        );
        let cases: [Row; 30] = [
            (
                "data:image/png;base64,iVBORw0KGgo=",
                false,
                Some((
                    "iVBORw0KGgo=",
                    &[137, 80, 78, 71, 13, 10, 26, 10],
                    "image/png",
                )),
            ),
            (
                "  data:IMAGE/JPG;base64,/9j/4AAQ  ",
                false,
                Some(("/9j/4AAQ", &[255, 216, 255, 224, 0, 16], "image/jpeg")),
            ),
            (
                "data:image/png;base64,QQ",
                false,
                Some(("QQ", &[65], "image/png")),
            ),
            (
                "data:image/png;base64,QQ=",
                false,
                Some(("QQ=", &[65], "image/png")),
            ),
            (
                "data:image/png;base64,QQ==",
                false,
                Some(("QQ==", &[65], "image/png")),
            ),
            (
                "data:image/png;base64,QUJD",
                false,
                Some(("QUJD", &[65, 66, 67], "image/png")),
            ),
            ("data:image/png;base64,QUJDR", false, None),
            (
                "data:image/png;base64,QUJDR=",
                false,
                Some(("QUJDR=", &[65, 66, 67], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDR==",
                false,
                Some(("QUJDR==", &[65, 66, 67], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDRA=\u{3000}",
                false,
                Some(("QUJDRA=", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDRA=",
                false,
                Some(("QUJDRA=", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDRA==",
                false,
                Some(("QUJDRA==", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDRE=",
                false,
                Some(("QUJDRE=", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDREV=",
                false,
                Some(("QUJDREV=", &[65, 66, 67, 68, 69], "image/png")),
            ),
            (
                "data:image/png;base64,QUJDRE==",
                false,
                Some(("QUJDRE==", &[65, 66, 67, 68], "image/png")),
            ),
            ("data:image/png;base64,QUJ DRA==", false, None),
            (
                "data:image/png;base64,QUJ DRA==",
                true,
                Some(("QUJDRA==", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJ\u{a0}DRA==",
                true,
                Some(("QUJDRA==", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/png;base64,QUJ\nDRA==",
                true,
                Some(("QUJDRA==", &[65, 66, 67, 68], "image/png")),
            ),
            (
                "data:image/svg+xml;base64,PHN2Zz4=",
                false,
                Some(("PHN2Zz4=", &[60, 115, 118, 103, 62], "image/svg+xml")),
            ),
            ("data:image/png;base64,====", false, None),
            ("data:image/png;base64,A===", false, None),
            (
                "data:image/png;base64,AA==",
                false,
                Some(("AA==", &[0], "image/png")),
            ),
            ("data:image/png;base64,_-==", false, None),
            ("data:image/\u{212a};base64,QQ==", false, None),
            ("data:image/x;base64,", false, None),
            ("data:text/plain;base64,QQ==", false, None),
            ("data:image/png;base64,QUJDRA=x", false, None),
            ("data:image/png;base64,QUJD===", false, None),
            ("", false, None),
        ];
        for (input, allow, expected) in cases {
            let parsed = parse_image_data_url(
                input,
                ParseImageDataUrlOptions {
                    allow_whitespace: Some(allow),
                },
            );
            match expected {
                None => assert_eq!(parsed, None, "{input:?}"),
                Some((base64, data, media_type)) => {
                    let parsed = parsed.unwrap_or_else(|| panic!("{input:?} parses"));
                    assert_eq!(parsed.base64, base64, "{input:?}");
                    assert_eq!(parsed.data, data, "{input:?}");
                    assert_eq!(parsed.media_type, media_type, "{input:?}");
                    assert_eq!(
                        parsed.data_url,
                        format!("data:{media_type};base64,{base64}"),
                        "{input:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn detects_media_types_by_magic_bytes() {
        let cases: [(&[u8], Option<DetectedImageMediaType>); 6] = [
            (
                &[0x89, 0x50, 0x4e, 0x47],
                Some(DetectedImageMediaType::ImagePng),
            ),
            (&[0xff, 0xd8, 0xff], Some(DetectedImageMediaType::ImageJpeg)),
            (&[0x47, 0x49, 0x46], Some(DetectedImageMediaType::ImageGif)),
            (
                &[0x52, 0x49, 0x46, 0x46, 0, 0, 0, 0, 0x57, 0x45, 0x42, 0x50],
                Some(DetectedImageMediaType::ImageWebp),
            ),
            (&[0x52, 0x49, 0x46, 0x46], None),
            (&[0x89, 0x50], None),
        ];
        for (bytes, expected) in cases {
            assert_eq!(detect_image_media_type(bytes), expected, "{bytes:?}");
        }
        assert_eq!(normalize_image_media_type("IMAGE/JPG"), "image/jpeg");
        assert_eq!(normalize_image_media_type("Image/Png"), "image/png");
    }
}
