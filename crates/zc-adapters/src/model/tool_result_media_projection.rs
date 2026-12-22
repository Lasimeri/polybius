//! Port of `apps/zcode-cli/packages/adapters/src/model/tool-result-media-projection.ts`
//! (229 lines): how the media of a structured tool result reaches a model (inline, or as a
//! following user message for chat-style providers).

use zc_aisdk::prompt::{DataContent, ImagePart, MessageFilePart, UserContentPart};
use zc_aisdk::types::TextPart;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, ModelTextContentBlock,
    model_message_content_to_text,
};
use zc_contracts::model::media_policy::get_unsupported_model_input_media_kind;
use zc_contracts::model::model::ModelInputFormat;
use zc_cua::frame_contract::contains_official_cua_image_ref_credential_text;

use super::media_transform_policy::{data_url_to_data_content, unsupported_input_media_text};
use super::tool_transform::ToolTransformProviderKind;

/// `ToolResultMediaProjectionOptions`.
#[derive(Debug, Clone, Default)]
pub struct ToolResultMediaProjectionOptions {
    /// The wire API format.
    pub api_format: Option<String>,
    /// The provider API kind.
    pub provider_kind: Option<ToolTransformProviderKind>,
    /// Whether media is stripped.
    pub strip_media: Option<bool>,
    /// The model's input formats.
    pub input_format: Option<ModelInputFormat>,
    /// The tool name.
    pub tool_name: String,
}

const TOOL_RESULT_MEDIA_INTRO_PREFIX: &str = "Tool result media from";

/// `shouldTextifyStructuredToolResults`.
pub fn should_textify_structured_tool_results(
    api_format: Option<&str>,
    provider_kind: Option<ToolTransformProviderKind>,
) -> bool {
    if let Some(api_format) = api_format {
        return api_format == "openai-chat-completions";
    }
    // Root cause: the openai kind uses the Responses API; judging by the broad OpenAI-like
    // family would project it as Chat Completions tool text plus a synthetic user message.
    // Without an explicit format only the providers that really use chat-style results fall
    // back; an explicit apiFormat always wins.
    matches!(
        provider_kind,
        Some(ToolTransformProviderKind::OpenaiCompatible | ToolTransformProviderKind::Gateway)
    )
}

/// Whether a tool result holds video media. AI SDK tool result parts have no video variant, so
/// such a result goes through textify plus a following user part for every provider kind,
/// including anthropic; otherwise the video is lost at the wire boundary.
pub fn tool_result_has_video_media(content: &ModelMessageContent) -> bool {
    match content {
        ModelMessageContent::Text(_) => false,
        ModelMessageContent::Blocks(blocks) => blocks
            .iter()
            .any(|block| matches!(block, ModelMessageContentBlock::Video(_))),
    }
}

/// Pairing rule (driven by the producer predicate): a text block right after a media block whose
/// content is a protected media credential (an image_ref issued by the producer) is that media's
/// paired text. When the projection defers media into a separate user message, the paired text
/// is deferred with it in order. Plain text is never a credential and never paired. The producer
/// order is image first, the image_ref right after it.
fn is_paired_text_block(
    content: &[ModelMessageContentBlock],
    index: usize,
    strip_media: Option<bool>,
    input_format: Option<&ModelInputFormat>,
) -> bool {
    let Some(ModelMessageContentBlock::Text(block)) = content.get(index) else {
        return false;
    };
    if block.text.trim().is_empty() {
        return false;
    }
    // Only a credential issued by the producer pairs; pairing any adjacent text would change
    // the media semantics of every tool.
    if !contains_official_cua_image_ref_credential_text(&block.text) {
        return false;
    }
    // Skipping blank text to find an earlier image would break the direct image -> image_ref
    // adjacency the producer defines.
    let Some(candidate) = index.checked_sub(1).and_then(|i| content.get(i)) else {
        return false;
    };
    let options = ToolResultMediaProjectionOptions {
        strip_media,
        input_format: input_format.cloned(),
        ..Default::default()
    };
    !content_block_to_user_media_parts(candidate, &options).is_empty()
}

fn paired_text_indexes(
    content: &[ModelMessageContentBlock],
    strip_media: Option<bool>,
    input_format: Option<&ModelInputFormat>,
) -> Vec<usize> {
    // With stripMedia the media is not deferred (toToolResultMediaUserParts returns nothing),
    // so the paired text must not be left out first, or it would vanish from every message.
    if strip_media == Some(true) {
        return Vec::new();
    }
    (0..content.len())
        .filter(|&index| is_paired_text_block(content, index, strip_media, input_format))
        .collect()
}

/// `toStructuredToolResultText`.
pub fn to_structured_tool_result_text(
    content: &ModelMessageContent,
    input_format: Option<&ModelInputFormat>,
) -> String {
    let blocks = match content {
        ModelMessageContent::Text(text) => return text.clone(),
        ModelMessageContent::Blocks(blocks) => blocks,
    };
    let paired = paired_text_indexes(blocks, None, input_format);
    let text_block = |text: String| ModelMessageContentBlock::Text(ModelTextContentBlock { text });
    let mapped: Vec<ModelMessageContentBlock> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            // Paired text is deferred with its media (see toToolResultMediaUserParts); it is
            // left out here so the model never sees the reference text twice in one request.
            if paired.contains(&index) {
                return text_block(String::new());
            }
            match unsupported_input_media_text(block, input_format) {
                Some(text) if !text.is_empty() => text_block(text),
                _ => block.clone(),
            }
        })
        .collect();
    model_message_content_to_text(&ModelMessageContent::Blocks(mapped))
}

fn text_part(text: String) -> UserContentPart {
    UserContentPart::Text(TextPart {
        text,
        provider_options: None,
    })
}

/// `toToolResultMediaUserParts`.
pub fn to_tool_result_media_user_parts(
    content: &ModelMessageContent,
    options: &ToolResultMediaProjectionOptions,
) -> Vec<UserContentPart> {
    let blocks = match content {
        ModelMessageContent::Text(_) => return Vec::new(),
        ModelMessageContent::Blocks(_) if options.strip_media == Some(true) => return Vec::new(),
        ModelMessageContent::Blocks(blocks) => blocks,
    };
    let paired = paired_text_indexes(blocks, options.strip_media, options.input_format.as_ref());

    let mut parts = vec![text_part(format!(
        "{TOOL_RESULT_MEDIA_INTRO_PREFIX} {}:",
        options.tool_name
    ))];
    // The separator only divides two consecutive paired texts (the producer emits image first,
    // so judging by the part count would insert a stray empty text between an image and its
    // image_ref).
    let mut last_pushed_was_paired_text = false;
    for (index, block) in blocks.iter().enumerate() {
        if let ModelMessageContentBlock::Text(text) = block
            && paired.contains(&index)
        {
            // Paired text enters the deferred message with its media, in the original order.
            if last_pushed_was_paired_text {
                parts.push(text_part("\n\n".into()));
            }
            parts.push(text_part(text.text.clone()));
            last_pushed_was_paired_text = true;
            continue;
        }
        let media_parts = content_block_to_user_media_parts(block, options);
        if media_parts.is_empty() {
            continue;
        }
        parts.extend(media_parts);
        last_pushed_was_paired_text = false;
    }
    if parts.len() > 1 { parts } else { Vec::new() }
}

fn unsupported(
    block: &ModelMessageContentBlock,
    options: &ToolResultMediaProjectionOptions,
) -> bool {
    options
        .input_format
        .as_ref()
        .is_some_and(|format| get_unsupported_model_input_media_kind(block, format).is_some())
}

fn content_block_to_user_media_parts(
    block: &ModelMessageContentBlock,
    options: &ToolResultMediaProjectionOptions,
) -> Vec<UserContentPart> {
    match block {
        ModelMessageContentBlock::Image(image) => {
            if unsupported(block, options) {
                return Vec::new();
            }
            let Some(data) = data_url_to_data_content(&image.data_url) else {
                return Vec::new();
            };
            vec![UserContentPart::Image(ImagePart {
                image: DataContent::Text(data.data),
                media_type: Some(image.media_type.clone()),
                provider_options: None,
            })]
        }
        ModelMessageContentBlock::Video(video) => {
            if unsupported(block, options) {
                return Vec::new();
            }
            let Some(data) = data_url_to_data_content(&video.data_url) else {
                return Vec::new();
            };
            // As on the user message side: a video/* file part goes to the patched provider
            // packages, which turn it into a video_url or video block.
            vec![UserContentPart::File(MessageFilePart {
                data: DataContent::Text(data.data),
                filename: None,
                media_type: video.media_type.clone(),
                provider_options: None,
            })]
        }
        ModelMessageContentBlock::File(file) => {
            if file.text.as_ref().is_some_and(|t| !t.is_empty()) {
                return Vec::new();
            }
            if unsupported(block, options) {
                return Vec::new();
            }
            let Some(data) = file.data_url.as_deref().and_then(data_url_to_data_content) else {
                return Vec::new();
            };
            vec![UserContentPart::File(MessageFilePart {
                data: DataContent::Text(data.data),
                filename: file.name.clone(),
                media_type: file.media_type.clone(),
                provider_options: None,
            })]
        }
        ModelMessageContentBlock::Text(_)
        | ModelMessageContentBlock::Reasoning(_)
        | ModelMessageContentBlock::ToolReference(_)
        | ModelMessageContentBlock::ResourceLink(_) => Vec::new(),
    }
}

/// A fail-closed guard (a coordinate frame reference must never reach the model without its
/// raster): a structured tool result that carries frame reference text whose media cannot be
/// delivered becomes an error as a whole (`undeliverableFrameReferenceText`).
pub fn undeliverable_frame_reference_text(
    content: &ModelMessageContent,
    strip_media: Option<bool>,
    input_format: Option<&ModelInputFormat>,
) -> Option<String> {
    let ModelMessageContent::Blocks(blocks) = content else {
        return None;
    };
    // The same embedded scan detector as MCP normalization and the hook: wrapping an image_ref
    // in prose does not bypass the guard.
    let frame_reference_indexes: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| match block {
            ModelMessageContentBlock::Text(text)
                if contains_official_cua_image_ref_credential_text(&text.text) =>
            {
                Some(index)
            }
            _ => None,
        })
        .collect();
    if frame_reference_indexes.is_empty() {
        return None;
    }
    let unavailable = concat!(
        "This tool returned a coordinate frame reference without a deliverable raster. ",
        "No image_ref or raster was exposed; do not use frame-bound coordinates. ",
        "Switch to an image-capable model and capture a new raster first."
    );
    if strip_media == Some(true) {
        return Some(unavailable.into());
    }
    // Every credential must be satisfied by the raster right before it; unrelated images of
    // the result cannot vouch for an orphan reference.
    if frame_reference_indexes
        .iter()
        .all(|&index| is_paired_text_block(blocks, index, strip_media, input_format))
    {
        None
    } else {
        Some(unavailable.into())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn blocks(value: Value) -> ModelMessageContent {
        serde_json::from_value(value).unwrap_or_else(|e| panic!("content fixture: {e}"))
    }

    #[test]
    fn chat_style_providers_defer_media_into_a_user_message() {
        assert!(should_textify_structured_tool_results(
            None,
            Some(ToolTransformProviderKind::OpenaiCompatible)
        ));
        assert!(!should_textify_structured_tool_results(
            Some("openai-responses"),
            Some(ToolTransformProviderKind::Gateway)
        ));
        let content = blocks(serde_json::json!([
            {"type": "text", "text": "shot"},
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,QUJD"}
        ]));
        let parts = to_tool_result_media_user_parts(
            &content,
            &ToolResultMediaProjectionOptions {
                tool_name: "Screenshot".into(),
                ..Default::default()
            },
        );
        assert_eq!(
            serde_json::to_string(&parts).unwrap_or_default(),
            r#"[{"type":"text","text":"Tool result media from Screenshot:"},{"type":"image","image":"QUJD","mediaType":"image/png"}]"#
        );
        assert!(tool_result_has_video_media(&blocks(serde_json::json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,AA=="}
        ]))));
    }
}
