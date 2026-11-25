//! Port of `apps/zcode-cli/packages/contracts/src/model/media-policy.ts`: which input media blocks
//! reach the provider, and the placeholder text for media a model does not support.
//!
//! `ModelInputFormat` is `zc_shared::model_config::ModelInputFormatData` (a sparse shape: every
//! capability is optional, and an absent one counts as unsupported, as `!format.supportsX`
//! does in the TypeScript). That file belongs to lanes o1-o3 and is not ported yet: the field
//! names used here (`supports_image`, `supports_pdf`, `supports_video` as `Option<bool>`) are
//! unverified.

use zc_json::number::is_js_whitespace;

use super::index::{ModelMessageContent, ModelMessageContentBlock, model_message_content_to_text};
use super::model::ModelInputFormat;

/// `"image input" | "PDF input" | "video input"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnsupportedModelInputMediaKind {
    /// `"image input"`
    ImageInput,
    /// `"PDF input"`
    PdfInput,
    /// `"video input"`
    VideoInput,
}

impl UnsupportedModelInputMediaKind {
    /// The text of the kind, as it appears in the placeholder.
    pub fn as_str(self) -> &'static str {
        match self {
            UnsupportedModelInputMediaKind::ImageInput => "image input",
            UnsupportedModelInputMediaKind::PdfInput => "PDF input",
            UnsupportedModelInputMediaKind::VideoInput => "video input",
        }
    }
}

/// `isProviderVisibleModelInputMediaBlock(block)`.
pub fn is_provider_visible_model_input_media_block(block: &ModelMessageContentBlock) -> bool {
    matches!(block, ModelMessageContentBlock::Image(_))
        || is_provider_visible_pdf_model_input_block(block)
        || is_provider_visible_video_model_input_block(block)
}

/// `isProviderVisiblePdfModelInputBlock(block)`: a PDF file block with data and without
/// usable extracted text.
pub fn is_provider_visible_pdf_model_input_block(block: &ModelMessageContentBlock) -> bool {
    let ModelMessageContentBlock::File(file) = block else {
        return false;
    };
    let essence = file
        .media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim_matches(is_js_whitespace)
        .to_lowercase();
    essence == "application/pdf"
        && file.data_url.is_some()
        // When the PDF's extracted text is an empty string, the adapter falls back to sending
        // the file data. Only non-empty text can replace the provider-visible PDF file data.
        && file.text.as_deref().is_none_or(str::is_empty)
}

/// `isProviderVisibleVideoModelInputBlock(block)`: a video or file block with a `video/` media
/// type and data.
pub fn is_provider_visible_video_model_input_block(block: &ModelMessageContentBlock) -> bool {
    let (media_type, has_data) = match block {
        ModelMessageContentBlock::Video(video) => (video.media_type.as_str(), true),
        ModelMessageContentBlock::File(file) => (file.media_type.as_str(), file.data_url.is_some()),
        _ => return false,
    };
    media_type.to_lowercase().starts_with("video/") && has_data
}

/// `getUnsupportedModelInputMediaKind(block, inputFormat)`.
pub fn get_unsupported_model_input_media_kind(
    block: &ModelMessageContentBlock,
    input_format: &ModelInputFormat,
) -> Option<UnsupportedModelInputMediaKind> {
    if matches!(block, ModelMessageContentBlock::Image(_))
        && input_format.supports_image != Some(true)
    {
        return Some(UnsupportedModelInputMediaKind::ImageInput);
    }
    if is_provider_visible_pdf_model_input_block(block) && input_format.supports_pdf != Some(true) {
        return Some(UnsupportedModelInputMediaKind::PdfInput);
    }
    if is_provider_visible_video_model_input_block(block)
        && input_format.supports_video != Some(true)
    {
        return Some(UnsupportedModelInputMediaKind::VideoInput);
    }
    None
}

/// `createUnsupportedModelInputMediaText(block, unsupportedKind)`: the block's model-visible
/// placeholder followed by the omission notice.
pub fn create_unsupported_model_input_media_text(
    block: &ModelMessageContentBlock,
    unsupported_kind: UnsupportedModelInputMediaKind,
) -> String {
    let text = model_message_content_to_text(&ModelMessageContent::Blocks(vec![block.clone()]));
    let placeholder = if text.is_empty() {
        "[Attached media]".to_string()
    } else {
        text
    };
    format!(
        "{placeholder}\n[Media omitted from provider request because the selected model does not support {}.]",
        unsupported_kind.as_str()
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn block(value: serde_json::Value) -> ModelMessageContentBlock {
        serde_json::from_value(value).expect("a content block")
    }

    fn input_format(image: bool, video: bool, pdf: bool) -> ModelInputFormat {
        serde_json::from_value(json!({
            "supportsText": true,
            "supportsImage": image,
            "supportsVideo": video,
            "supportsAudio": false,
            "supportsPdf": pdf
        }))
        .expect("an input format")
    }

    #[test]
    fn classifies_unsupported_images_using_shared_model_visible_placeholder_text() {
        let image = block(json!({
            "type": "image",
            "mediaType": "image/png",
            "dataUrl": "data:image/png;base64,aW1hZ2U=",
            "source": { "id": "image-1", "kind": "inline", "placeholder": "[image #1]" }
        }));
        assert!(is_provider_visible_model_input_media_block(&image));
        assert_eq!(
            get_unsupported_model_input_media_kind(&image, &input_format(false, true, true)),
            Some(UnsupportedModelInputMediaKind::ImageInput)
        );
        assert_eq!(
            create_unsupported_model_input_media_text(
                &image,
                UnsupportedModelInputMediaKind::ImageInput
            ),
            "[Attached image/png: [image #1]]\n[Media omitted from provider request because the selected model does not support image input.]"
        );
    }

    #[test]
    fn treats_pdf_file_data_as_media_only_when_extracted_text_is_missing_or_empty() {
        let with_text = block(json!({
            "type": "file",
            "mediaType": "application/pdf",
            "name": "report.pdf",
            "dataUrl": "data:application/pdf;base64,cGRm",
            "text": "extracted pdf text"
        }));
        let empty_text = block(json!({
            "type": "file",
            "mediaType": "application/pdf",
            "name": "empty.pdf",
            "dataUrl": "data:application/pdf;base64,cGRm",
            "text": ""
        }));
        assert!(!is_provider_visible_model_input_media_block(&with_text));
        assert!(is_provider_visible_model_input_media_block(&empty_text));
        assert_eq!(
            get_unsupported_model_input_media_kind(&empty_text, &input_format(true, true, false)),
            Some(UnsupportedModelInputMediaKind::PdfInput)
        );
        assert_eq!(
            create_unsupported_model_input_media_text(
                &empty_text,
                UnsupportedModelInputMediaKind::PdfInput
            ),
            "[Attached application/pdf: empty.pdf]\n[Media omitted from provider request because the selected model does not support PDF input.]"
        );
    }

    #[test]
    fn classifies_video_file_data_using_the_model_video_capability() {
        let video = block(json!({
            "type": "file",
            "mediaType": "video/mp4",
            "name": "demo.mp4",
            "dataUrl": "data:video/mp4;base64,dmlkZW8="
        }));
        assert!(is_provider_visible_model_input_media_block(&video));
        assert_eq!(
            get_unsupported_model_input_media_kind(&video, &input_format(true, false, true)),
            Some(UnsupportedModelInputMediaKind::VideoInput)
        );
        assert_eq!(
            get_unsupported_model_input_media_kind(&video, &input_format(true, true, true)),
            None
        );
    }
}
