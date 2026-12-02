//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-path-reference.ts`: an
//! inline text attachment, an attachment sent by local path (with the reason the model reads),
//! and the MIME type of an attachment path.
//!
//! `Buffer.byteLength(content, "utf8")` is the length of the Rust string (UTF-8 bytes).
//! `isTextLikePath` keeps the original's regular expression with its `iu` flags
//! (`zc_regex::JsRegex`), so Unicode case folding applies as in JavaScript.

use std::sync::OnceLock;

use zc_contracts::interfaces::session_store_port::{
    AttachmentPreview, AttachmentRecoverability, AttachmentStorageKind, AttachmentStorageMetadata,
    FilePartSource,
};
use zc_contracts::model::index::{ModelMessageContentBlock, ModelTextContentBlock};
use zc_contracts::tools::read::ReadVideoMimeType;
use zc_regex::JsRegex;

use super::attachment_artifacts::safe_attachment_original_ref;
use super::attachment_video::infer_video_mime_from_path;
use crate::agent::turn_state::{TurnAttachment, TurnAttachmentType};
use crate::runtime::deps::basename;
use crate::runtime::types::ResolvedTurnAttachment;

/// `PathReferenceReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathReferenceReason {
    /// `binary_file`.
    BinaryFile,
    /// `deferred_clipboard_text`.
    DeferredClipboardText,
    /// `deferred_topic_history`.
    DeferredTopicHistory,
    /// `image_too_large`.
    ImageTooLarge,
    /// `pdf_too_large`.
    PdfTooLarge,
    /// `text_too_large`.
    TextTooLarge,
    /// `video_too_large`.
    VideoTooLarge,
}

/// `resolvedInlineTextAttachment`.
pub fn resolved_inline_text_attachment(
    attachment: &TurnAttachment,
    index: usize,
) -> ResolvedTurnAttachment {
    let content = attachment.content.clone().unwrap_or_default();
    let placeholder = attachment
        .path
        .clone()
        .unwrap_or_else(|| format!("attachment-{}", index + 1));
    let byte_length = content.len() as i64;
    ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: content.clone(),
        }),
        filename: attachment
            .path
            .as_deref()
            .filter(|path| !path.is_empty())
            .map(basename),
        metadata: AttachmentStorageMetadata {
            original_url: safe_attachment_original_ref(attachment),
            preview: Some(AttachmentPreview {
                text: Some(content),
                truncated: Some(false),
                original_bytes: Some(byte_length),
                ..AttachmentPreview::default()
            }),
            recoverability: Some(AttachmentRecoverability::ProviderReady),
            size_bytes: Some(byte_length),
            storage_kind: Some(AttachmentStorageKind::Inline),
            ..AttachmentStorageMetadata::default()
        },
        mime: "text/plain".to_string(),
        source: None,
        url: placeholder,
    }
}

/// The `options` of [`resolved_path_reference_attachment`].
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPathReferenceAttachmentOptions {
    /// `filename`.
    pub filename: Option<String>,
    /// `mime`.
    pub mime: Option<String>,
    /// `reason`.
    pub reason: PathReferenceReason,
    /// `sizeBytes`.
    pub size_bytes: Option<i64>,
    /// `source`.
    pub source: Option<FilePartSource>,
}

/// `resolvedPathReferenceAttachment`.
pub fn resolved_path_reference_attachment(
    attachment: &TurnAttachment,
    placeholder: &str,
    options: ResolvedPathReferenceAttachmentOptions,
) -> ResolvedTurnAttachment {
    let mime = options.mime.unwrap_or_else(|| {
        if attachment.type_ == TurnAttachmentType::Image {
            "image/*".to_string()
        } else {
            "application/octet-stream".to_string()
        }
    });
    let content = [
        format!("Attached {mime}: {placeholder}"),
        format!(
            "The file was sent by local path because {}.",
            format_path_reference_reason(options.reason)
        ),
        "Use the available file reading tools if you need to inspect the file contents."
            .to_string(),
    ]
    .join("\n");
    ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: content.clone(),
        }),
        filename: options.filename,
        metadata: AttachmentStorageMetadata {
            original_url: safe_attachment_original_ref(attachment),
            recoverability: Some(AttachmentRecoverability::MetadataOnly),
            size_bytes: options.size_bytes,
            storage_kind: Some(AttachmentStorageKind::LocalRef),
            // When the explanation lived only in contentBlock, a cold recovery lost the
            // degradation reason and the reading hint, which changed the model's history prefix.
            path_reference_text: Some(content),
            ..AttachmentStorageMetadata::default()
        },
        mime,
        source: options.source,
        url: attachment
            .path
            .clone()
            .or_else(|| attachment.content.clone())
            .unwrap_or_default(),
    }
}

/// `isDataOrArtifactUrl`.
pub fn is_data_or_artifact_url(content: &str) -> bool {
    content.starts_with("data:") || content.starts_with("zcode-artifact://")
}

/// `isTextLikePath`.
pub fn is_text_like_path(path: &str) -> bool {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            JsRegex::new(
                r"\.(cjs|conf|cpp|cs|css|csv|go|h|hpp|html|ini|java|js|json|jsx|log|md|mjs|py|rs|sh|sql|toml|ts|tsx|txt|xml|yaml|yml)$",
                "iu",
            )
            .expect("the text-like path pattern is a valid regular expression")
        })
        .is_match(path)
}

/// `inferAttachmentMimeFromPath`.
pub fn infer_attachment_mime_from_path(path: &str) -> String {
    let extension = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    if extension == "pdf" {
        return "application/pdf".to_string();
    }
    if extension == "json" {
        return "application/json".to_string();
    }
    if extension == "csv" {
        return "text/csv".to_string();
    }
    if extension == "md" {
        return "text/markdown".to_string();
    }
    // The video extension mapping reuses attachment-video's single source of truth, so the
    // same table is not kept in two places.
    if let Some(video_mime) = infer_video_mime_from_path(path) {
        return video_mime_text(video_mime).to_string();
    }
    if is_text_like_path(path) {
        "text/plain".to_string()
    } else {
        "application/octet-stream".to_string()
    }
}

/// The string value of a `VideoInputMimeType` (the contracts enum has no string accessor; also
/// used by attachment_media_resolver).
pub(crate) fn video_mime_text(mime: ReadVideoMimeType) -> &'static str {
    match mime {
        ReadVideoMimeType::Mp4 => "video/mp4",
        ReadVideoMimeType::Quicktime => "video/quicktime",
        ReadVideoMimeType::Webm => "video/webm",
        ReadVideoMimeType::Matroska => "video/x-matroska",
        ReadVideoMimeType::M4v => "video/x-m4v",
        ReadVideoMimeType::Msvideo => "video/x-msvideo",
    }
}

/// `formatPathReferenceReason`.
fn format_path_reference_reason(reason: PathReferenceReason) -> &'static str {
    match reason {
        PathReferenceReason::DeferredTopicHistory => {
            "topic history is provided for on-demand reading"
        }
        PathReferenceReason::DeferredClipboardText => {
            "it is a pasted-text temporary attachment that is deferred to keep the model context small"
        }
        PathReferenceReason::ImageTooLarge => "the image is larger than the inline media budget",
        PathReferenceReason::PdfTooLarge => "the PDF is larger than the inline PDF input limit",
        PathReferenceReason::TextTooLarge => "the text file is larger than the inline text budget",
        PathReferenceReason::VideoTooLarge => {
            "the video is larger than the ZCode video input limit"
        }
        PathReferenceReason::BinaryFile => "the file is not a known text attachment",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn attachment(
        type_: TurnAttachmentType,
        path: Option<&str>,
        content: Option<&str>,
    ) -> TurnAttachment {
        TurnAttachment {
            type_,
            path: path.map(str::to_string),
            content: content.map(str::to_string),
            source_kind: None,
            message_count: None,
            filename: None,
            mime_type: None,
            size_bytes: None,
        }
    }

    /// The JSON the original prints for a resolved attachment (absent keys left out).
    fn printed(resolved: &ResolvedTurnAttachment) -> Value {
        let mut value = json!({
            "contentBlock": serde_json::to_value(&resolved.content_block)
                .expect("a content block serializes"),
            "metadata": serde_json::to_value(&resolved.metadata).expect("metadata serializes"),
            "mime": resolved.mime,
            "url": resolved.url,
        });
        if let Some(filename) = &resolved.filename {
            value["filename"] = json!(filename);
        }
        value
    }

    fn reason_text(mime: &str, placeholder: &str, reason: &str) -> String {
        format!(
            "Attached {mime}: {placeholder}\nThe file was sent by local path because {reason}.\nUse the available file reading tools if you need to inspect the file contents."
        )
    }

    #[test]
    fn inline_text_matches_the_original() {
        let with_path = resolved_inline_text_attachment(
            &attachment(
                TurnAttachmentType::File,
                Some("/d/notes.md"),
                Some("h\u{e9}llo"),
            ),
            0,
        );
        assert_eq!(
            printed(&with_path),
            json!({"contentBlock":{"type":"text","text":"h\u{e9}llo"},"filename":"notes.md","metadata":{"originalUrl":"/d/notes.md","preview":{"text":"h\u{e9}llo","truncated":false,"originalBytes":6},"recoverability":"provider_ready","sizeBytes":6,"storageKind":"inline"},"mime":"text/plain","url":"/d/notes.md"})
        );
        let without =
            resolved_inline_text_attachment(&attachment(TurnAttachmentType::File, None, None), 3);
        assert_eq!(
            printed(&without),
            json!({"contentBlock":{"type":"text","text":""},"metadata":{"preview":{"text":"","truncated":false,"originalBytes":0},"recoverability":"provider_ready","sizeBytes":0,"storageKind":"inline"},"mime":"text/plain","url":"attachment-4"})
        );
    }

    #[test]
    fn path_references_match_the_original() {
        let cases = [
            (
                PathReferenceReason::BinaryFile,
                "the file is not a known text attachment",
            ),
            (
                PathReferenceReason::DeferredClipboardText,
                "it is a pasted-text temporary attachment that is deferred to keep the model context small",
            ),
            (
                PathReferenceReason::DeferredTopicHistory,
                "topic history is provided for on-demand reading",
            ),
            (
                PathReferenceReason::ImageTooLarge,
                "the image is larger than the inline media budget",
            ),
            (
                PathReferenceReason::PdfTooLarge,
                "the PDF is larger than the inline PDF input limit",
            ),
            (
                PathReferenceReason::TextTooLarge,
                "the text file is larger than the inline text budget",
            ),
            (
                PathReferenceReason::VideoTooLarge,
                "the video is larger than the ZCode video input limit",
            ),
        ];
        for (reason, text) in cases {
            let resolved = resolved_path_reference_attachment(
                &attachment(TurnAttachmentType::File, Some("/d/x.bin"), None),
                "x.bin",
                ResolvedPathReferenceAttachmentOptions {
                    filename: None,
                    mime: None,
                    reason,
                    size_bytes: None,
                    source: None,
                },
            );
            let content = reason_text("application/octet-stream", "x.bin", text);
            assert_eq!(
                printed(&resolved),
                json!({"contentBlock":{"type":"text","text":content},"metadata":{"originalUrl":"/d/x.bin","recoverability":"metadata_only","storageKind":"local_ref","pathReferenceText":content},"mime":"application/octet-stream","url":"/d/x.bin"})
            );
        }

        let image = resolved_path_reference_attachment(
            &attachment(
                TurnAttachmentType::Image,
                None,
                Some("data:image/png;base64,AA"),
            ),
            "img",
            ResolvedPathReferenceAttachmentOptions {
                filename: Some("i.png".to_string()),
                mime: None,
                reason: PathReferenceReason::ImageTooLarge,
                size_bytes: Some(5),
                source: None,
            },
        );
        let content = reason_text(
            "image/*",
            "img",
            "the image is larger than the inline media budget",
        );
        assert_eq!(
            printed(&image),
            json!({"contentBlock":{"type":"text","text":content},"filename":"i.png","metadata":{"originalUrl":"inline:data-url","recoverability":"metadata_only","sizeBytes":5,"storageKind":"local_ref","pathReferenceText":content},"mime":"image/*","url":"data:image/png;base64,AA"})
        );

        let with_mime = resolved_path_reference_attachment(
            &attachment(TurnAttachmentType::File, None, None),
            "p",
            ResolvedPathReferenceAttachmentOptions {
                filename: None,
                mime: Some("application/zip".to_string()),
                reason: PathReferenceReason::BinaryFile,
                size_bytes: None,
                source: None,
            },
        );
        let content = reason_text(
            "application/zip",
            "p",
            "the file is not a known text attachment",
        );
        assert_eq!(
            printed(&with_mime),
            json!({"contentBlock":{"type":"text","text":content},"metadata":{"recoverability":"metadata_only","storageKind":"local_ref","pathReferenceText":content},"mime":"application/zip","url":""})
        );
    }

    #[test]
    fn path_kinds_match_the_original() {
        let text_like = [
            ("a.TS", true),
            ("a.ts.bak", false),
            ("README", false),
            ("x.Yml", true),
            ("dir.md/file", false),
            ("a.py", true),
            ("a.rs", true),
            ("a.tsx", true),
            ("a.csv", true),
            ("a.cJs", true),
        ];
        for (path, expected) in text_like {
            assert_eq!(is_text_like_path(path), expected, "{path}");
        }
        let mimes = [
            ("a.PDF", "application/pdf"),
            ("a.json", "application/json"),
            ("a.csv", "text/csv"),
            ("a.md", "text/markdown"),
            ("a.MOV", "video/quicktime"),
            ("clip.webm", "video/webm"),
            ("a.mkv", "video/x-matroska"),
            ("a.ts", "text/plain"),
            ("noext", "application/octet-stream"),
            ("a.png", "application/octet-stream"),
            ("dir.d/x.Json", "application/json"),
            ("a.m4v", "video/x-m4v"),
        ];
        for (path, expected) in mimes {
            assert_eq!(infer_attachment_mime_from_path(path), expected, "{path}");
        }
        let urls = [
            ("data:x", true),
            ("zcode-artifact://y", true),
            ("/p", false),
            ("DATA:x", false),
        ];
        for (content, expected) in urls {
            assert_eq!(is_data_or_artifact_url(content), expected, "{content}");
        }
    }
}
