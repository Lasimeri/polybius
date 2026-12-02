//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-placeholder.ts`: an
//! attachment that could not be sent, resolved to a placeholder text block with metadata only.
//!
//! The original's `options = {}` object is [`ResolvedPlaceholderAttachmentOptions`]
//! (`Default` is the empty object).

use zc_contracts::interfaces::session_store_port::{
    AttachmentRecoverability, AttachmentStorageKind, AttachmentStorageMetadata, FilePartSource,
};
use zc_contracts::model::index::{ModelMessageContentBlock, ModelTextContentBlock};

use super::attachment_artifacts::safe_attachment_original_ref;
use crate::agent::turn_state::{TurnAttachment, TurnAttachmentType};
use crate::runtime::types::ResolvedTurnAttachment;

/// The `options` of [`resolved_placeholder_attachment`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedPlaceholderAttachmentOptions {
    /// `filename`.
    pub filename: Option<String>,
    /// `mime`.
    pub mime: Option<String>,
    /// `sizeBytes`.
    pub size_bytes: Option<i64>,
    /// `source`.
    pub source: Option<FilePartSource>,
}

/// `resolvedPlaceholderAttachment`.
pub fn resolved_placeholder_attachment(
    attachment: &TurnAttachment,
    placeholder: &str,
    error_code: &str,
    options: ResolvedPlaceholderAttachmentOptions,
) -> ResolvedTurnAttachment {
    let mime = options.mime.unwrap_or_else(|| match attachment.type_ {
        TurnAttachmentType::Image => "image/*".to_string(),
        TurnAttachmentType::Pdf => "application/pdf".to_string(),
        _ => "text/plain".to_string(),
    });
    let safe_original_ref = safe_attachment_original_ref(attachment);
    let has_path = attachment
        .path
        .as_deref()
        .is_some_and(|path| !path.is_empty());
    // An invalid media data URL was already degraded to placeholder text, yet its base64 body
    // used to reach the session through the file part's url. A PDF must not write a data URL
    // into part.data; a recoverable artifact URI is kept for later diagnosis and for a retry
    // through the established authorization path.
    let url = if matches!(
        attachment.type_,
        TurnAttachmentType::Video | TurnAttachmentType::Pdf
    ) {
        match attachment.content.as_deref() {
            Some(content) if content.starts_with("zcode-artifact://") => content.to_string(),
            _ => attachment.path.clone().unwrap_or_else(|| {
                if attachment.type_ == TurnAttachmentType::Pdf {
                    "inline:pdf".to_string()
                } else {
                    safe_original_ref.clone().unwrap_or_default()
                }
            }),
        }
    } else {
        attachment
            .path
            .clone()
            .or_else(|| attachment.content.clone())
            .unwrap_or_default()
    };
    ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: format!("[Attached {mime}: {placeholder}]"),
        }),
        filename: options.filename,
        metadata: AttachmentStorageMetadata {
            error_code: Some(error_code.to_string()),
            original_url: safe_original_ref,
            recoverability: Some(AttachmentRecoverability::MetadataOnly),
            size_bytes: options.size_bytes,
            storage_kind: Some(if has_path {
                AttachmentStorageKind::LocalRef
            } else {
                AttachmentStorageKind::MetadataOnly
            }),
            ..AttachmentStorageMetadata::default()
        },
        mime,
        source: options.source,
        url,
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

    #[test]
    fn placeholders_match_the_original() {
        let cases = [
            (
                attachment(
                    TurnAttachmentType::Image,
                    None,
                    Some("data:image/png;base64,AA"),
                ),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached image/*: PH]"},"metadata":{"errorCode":"E_CODE","originalUrl":"inline:data-url","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"image/*","url":"data:image/png;base64,AA"}),
            ),
            (
                attachment(
                    TurnAttachmentType::Pdf,
                    None,
                    Some("data:application/pdf;base64,AA"),
                ),
                ResolvedPlaceholderAttachmentOptions {
                    filename: Some("a.pdf".to_string()),
                    size_bytes: Some(9),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: PH]"},"filename":"a.pdf","metadata":{"errorCode":"E_CODE","originalUrl":"inline:data-url","recoverability":"metadata_only","sizeBytes":9,"storageKind":"metadata_only"},"mime":"application/pdf","url":"inline:pdf"}),
            ),
            (
                attachment(TurnAttachmentType::Pdf, Some("/d/a.pdf"), None),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: PH]"},"metadata":{"errorCode":"E_CODE","originalUrl":"/d/a.pdf","recoverability":"metadata_only","storageKind":"local_ref"},"mime":"application/pdf","url":"/d/a.pdf"}),
            ),
            (
                attachment(
                    TurnAttachmentType::Video,
                    None,
                    Some("zcode-artifact://v/1"),
                ),
                ResolvedPlaceholderAttachmentOptions {
                    mime: Some("video/mp4".to_string()),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":"[Attached video/mp4: PH]"},"metadata":{"errorCode":"E_CODE","originalUrl":"zcode-artifact://v/1","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"video/mp4","url":"zcode-artifact://v/1"}),
            ),
            (
                attachment(
                    TurnAttachmentType::Video,
                    None,
                    Some("data:video/mp4;base64,AA"),
                ),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached text/plain: PH]"},"metadata":{"errorCode":"E_CODE","originalUrl":"inline:data-url","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"text/plain","url":"inline:data-url"}),
            ),
            (
                attachment(TurnAttachmentType::Video, None, None),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached text/plain: PH]"},"metadata":{"errorCode":"E_CODE","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"text/plain","url":""}),
            ),
            (
                attachment(TurnAttachmentType::File, Some("/d/a.txt"), Some("body")),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached text/plain: PH]"},"metadata":{"errorCode":"E_CODE","originalUrl":"/d/a.txt","recoverability":"metadata_only","storageKind":"local_ref"},"mime":"text/plain","url":"/d/a.txt"}),
            ),
            (
                attachment(TurnAttachmentType::File, None, None),
                ResolvedPlaceholderAttachmentOptions::default(),
                json!({"contentBlock":{"type":"text","text":"[Attached text/plain: PH]"},"metadata":{"errorCode":"E_CODE","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"text/plain","url":""}),
            ),
        ];
        for (attachment, options, expected) in cases {
            let resolved = resolved_placeholder_attachment(&attachment, "PH", "E_CODE", options);
            assert_eq!(printed(&resolved), expected, "{attachment:?}");
        }
    }
}
