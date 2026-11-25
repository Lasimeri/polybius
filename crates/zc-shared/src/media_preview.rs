//! Port of `packages/shared/src/media-preview.ts`: the media formats the assistant and the
//! workspace preview, shared by the renderer and the host.
//!
//! The format table is static, so [`MediaPreviewFormat`] holds `&'static str` and is only
//! serialized.

use serde::Serialize;

/// Audio or video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaPreviewKind {
    /// `"audio"`
    Audio,
    /// `"video"`
    Video,
}

/// One previewable format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPreviewFormat {
    /// The lower-case file extension with its dot.
    pub extension: &'static str,
    /// Audio or video.
    pub kind: MediaPreviewKind,
    /// The media type.
    pub media_type: &'static str,
}

const fn format(
    extension: &'static str,
    kind: MediaPreviewKind,
    media_type: &'static str,
) -> MediaPreviewFormat {
    MediaPreviewFormat {
        extension,
        kind,
        media_type,
    }
}

/// Every previewable format, in lookup order.
pub const MEDIA_PREVIEW_FORMATS: &[MediaPreviewFormat] = &[
    format(".mp4", MediaPreviewKind::Video, "video/mp4"),
    format(".mov", MediaPreviewKind::Video, "video/quicktime"),
    format(".webm", MediaPreviewKind::Video, "video/webm"),
    format(".m4v", MediaPreviewKind::Video, "video/x-m4v"),
    format(".mp3", MediaPreviewKind::Audio, "audio/mpeg"),
    format(".wav", MediaPreviewKind::Audio, "audio/wav"),
    format(".m4a", MediaPreviewKind::Audio, "audio/mp4"),
    format(".ogg", MediaPreviewKind::Audio, "audio/ogg"),
    format(".opus", MediaPreviewKind::Audio, "audio/opus"),
    format(".flac", MediaPreviewKind::Audio, "audio/flac"),
    format(".weba", MediaPreviewKind::Audio, "audio/webm"),
];

/// The format of `path` by its extension (case-insensitive, either slash), or `None`.
pub fn get_media_preview_format(path: &str) -> Option<&'static MediaPreviewFormat> {
    let normalized_path = path.replace('\\', "/").to_lowercase();
    MEDIA_PREVIEW_FORMATS
        .iter()
        .find(|format| normalized_path.ends_with(format.extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_formats_case_insensitively() {
        let cases = [
            ("C:\\Videos\\Clip.MP4", Some("video/mp4")),
            ("/a/b/song.flac", Some("audio/flac")),
            ("voice.WEBA", Some("audio/webm")),
            ("movie.webm", Some("video/webm")),
            ("notes.txt", None),
            ("mp4", None),
        ];
        for (path, media_type) in cases {
            assert_eq!(
                get_media_preview_format(path).map(|format| format.media_type),
                media_type,
                "{path}"
            );
        }
    }

    #[test]
    fn serializes_with_camel_case_keys() {
        assert_eq!(
            serde_json::to_string(&MEDIA_PREVIEW_FORMATS[0]).expect("serializes"),
            r#"{"extension":".mp4","kind":"video","mediaType":"video/mp4"}"#
        );
    }
}
