//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-video.ts`: the media type
//! of a video path and the size check of inline video data URLs.
//!
//! The Read tool and the prompt attachments take the extension table from here, so it exists
//! once; the one source of the media types is the contracts' `ReadVideoOutput`.

use std::sync::OnceLock;

use zc_contracts::tools::read::ReadVideoMimeType;
use zc_regex::JsRegex;

use super::attachment_data_url::{base64_payload_byte_length, is_strict_base64_payload};

/// `VideoInputMimeType`: `ReadVideoOutput["mimeType"]`.
pub type VideoInputMimeType = ReadVideoMimeType;

/// `VIDEO_INPUT_MIME_BY_EXTENSION`, in the original's key order.
const VIDEO_INPUT_MIME_BY_EXTENSION: [(&str, VideoInputMimeType); 6] = [
    (".mp4", ReadVideoMimeType::Mp4),
    (".m4v", ReadVideoMimeType::M4v),
    (".mov", ReadVideoMimeType::Quicktime),
    (".webm", ReadVideoMimeType::Webm),
    (".mkv", ReadVideoMimeType::Matroska),
    (".avi", ReadVideoMimeType::Msvideo),
];

/// `inferVideoMimeFromPath`: the media type of a supported video extension.
pub fn infer_video_mime_from_path(path: &str) -> Option<VideoInputMimeType> {
    let lower = path.to_lowercase();
    for (extension, mime) in VIDEO_INPUT_MIME_BY_EXTENSION {
        if lower.ends_with(extension) {
            return Some(mime);
        }
    }
    None
}

/// The result of [`parse_inline_video_data_url`] (`{ mediaType, sizeBytes }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineVideoDataUrl {
    /// The media type, lower case, starting with `video/`.
    pub media_type: String,
    /// The decoded size.
    pub size_bytes: i64,
}

/// `parseInlineVideoDataUrl`: a `data:video/...;base64,` URL with a strict base64 payload.
/// A missing base64 marker, an invalid payload or a media type that is not a video used to
/// reach persistence or the plain-text path; all three are rejected here.
pub fn parse_inline_video_data_url(data_url: &str) -> Option<InlineVideoDataUrl> {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        JsRegex::new(r"^data:([^;,]+);base64,(.*)$", "i")
            .expect("the inline video pattern is a valid regular expression")
    });
    let captures = pattern.captures(data_url);
    let media_type = captures
        .as_ref()
        .and_then(|captures| captures.get(1))
        .map(|group| group.as_str().to_lowercase());
    let payload = captures
        .as_ref()
        .and_then(|captures| captures.get(2))
        .map(|group| group.as_str());
    let (Some(media_type), Some(payload)) = (media_type, payload) else {
        return None;
    };
    if !media_type.starts_with("video/") || !is_strict_base64_payload(payload) {
        return None;
    }
    Some(InlineVideoDataUrl {
        media_type,
        size_bytes: base64_payload_byte_length(payload),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn mime_from_path() {
        let cases = [
            ("a/B.MOV", Some(ReadVideoMimeType::Quicktime)),
            ("x.mp4.txt", None),
            ("clip.m4v", Some(ReadVideoMimeType::M4v)),
            ("film.MKV", Some(ReadVideoMimeType::Matroska)),
            ("a.avi", Some(ReadVideoMimeType::Msvideo)),
            ("b.webm", Some(ReadVideoMimeType::Webm)),
            ("c.mp4", Some(ReadVideoMimeType::Mp4)),
            ("d.gif", None),
        ];
        for (path, expected) in cases {
            assert_eq!(infer_video_mime_from_path(path), expected, "{path}");
        }
    }

    #[test]
    fn inline_video_data_urls() {
        let parsed = |value: &str| {
            parse_inline_video_data_url(value).map(|video| (video.media_type, video.size_bytes))
        };
        assert_eq!(
            parsed("data:Video/MP4;base64,dmlkZW8="),
            Some(("video/mp4".to_string(), 5))
        );
        assert_eq!(parsed("data:image/png;base64,aGk="), None);
        assert_eq!(parsed("data:video/mp4;base64,dm l"), None);
        assert_eq!(parsed("data:video/mp4;charset=x;base64,dmlkZW8="), None);
        assert_eq!(parsed("data:video/mp4;base64,dmlk\nZW8="), None);
        assert_eq!(
            parsed("data:video/webm;BASE64,"),
            Some(("video/webm".to_string(), 0))
        );
    }
}
