//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/media-capability.ts`: media the
//! selected model cannot read is replaced by text before the request.
//!
//! The messages are taken by value and returned unchanged when nothing is replaced (the
//! original returns the same array); a replaced message is rebuilt with copies of its other
//! blocks, as the original's `cloneContentBlock` does.

use std::collections::BTreeSet;

use serde_json::json;
use zc_contracts::logging::logger::{LogStatus, Logger};
use zc_contracts::model::media_policy::{
    create_unsupported_model_input_media_text, get_unsupported_model_input_media_kind,
    is_provider_visible_model_input_media_block, is_provider_visible_pdf_model_input_block,
    is_provider_visible_video_model_input_block,
};
use zc_contracts::model::{
    ModelInputFormat, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock,
    ModelTextContentBlock,
};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

use super::official_cua_media::{
    official_cua_image_ref_indexes_for_unavailable_media, official_cua_raster_unavailable_block,
};

/// `MediaCapabilityProjection`.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaCapabilityProjection {
    /// The messages as the model receives them.
    pub messages: Vec<ModelInputMessage>,
    /// Images replaced by text.
    pub omitted_image_count: i64,
    /// All media replaced by text.
    pub omitted_media_count: i64,
    /// PDFs replaced by text.
    pub omitted_pdf_count: i64,
    /// Videos replaced by text.
    pub omitted_video_count: i64,
    /// Provider-visible media kept.
    pub retained_media_count: i64,
}

/// `projectMessagesForInputFormat`: every media block the input format does not support becomes
/// its placeholder text; an official CUA image reference after such an image is cleared and the
/// image itself says the raster is not visible.
pub fn project_messages_for_input_format(
    messages: Vec<ModelInputMessage>,
    input_format: &ModelInputFormat,
) -> MediaCapabilityProjection {
    if input_format.supports_image && input_format.supports_pdf && input_format.supports_video {
        let retained_media_count = count_provider_visible_media(&messages);
        return MediaCapabilityProjection {
            messages,
            omitted_image_count: 0,
            omitted_media_count: 0,
            omitted_pdf_count: 0,
            omitted_video_count: 0,
            retained_media_count,
        };
    }

    let mut omitted_other_media_count = 0;
    let mut omitted_image_count = 0;
    let mut omitted_pdf_count = 0;
    let mut omitted_video_count = 0;
    let mut retained_media_count = 0;

    let mut projected_messages = Vec::with_capacity(messages.len());
    for message in messages {
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            projected_messages.push(message);
            continue;
        };

        let mut message_changed = false;
        let mut unavailable_media_indexes = BTreeSet::new();
        for (index, block) in blocks.iter().enumerate() {
            if unsupported_media_replacement(block, input_format).is_some() {
                unavailable_media_indexes.insert(index);
            }
        }
        let image_ref_indexes = official_cua_image_ref_indexes_for_unavailable_media(
            blocks,
            &unavailable_media_indexes,
        );
        let mut content = Vec::with_capacity(blocks.len());
        for (index, block) in blocks.iter().enumerate() {
            if image_ref_indexes.contains(&index) {
                message_changed = true;
                content.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
                    text: String::new(),
                }));
                continue;
            }
            let Some(replacement) = unsupported_media_replacement(block, input_format) else {
                if is_provider_visible_model_input_media_block(block) {
                    retained_media_count += 1;
                }
                content.push(clone_content_block(block));
                continue;
            };

            message_changed = true;
            if matches!(block, ModelMessageContentBlock::Image(_)) {
                omitted_image_count += 1;
            } else if is_provider_visible_pdf_model_input_block(block) {
                omitted_pdf_count += 1;
            } else if is_provider_visible_video_model_input_block(block) {
                omitted_video_count += 1;
            } else {
                omitted_other_media_count += 1;
            }
            content.push(if image_ref_indexes.contains(&(index + 1)) {
                official_cua_raster_unavailable_block()
            } else {
                replacement
            });
        }

        if !message_changed {
            projected_messages.push(message);
            continue;
        }

        projected_messages.push(ModelInputMessage {
            content: ModelMessageContent::Blocks(content),
            ..message
        });
    }

    let omitted_media_count =
        omitted_image_count + omitted_pdf_count + omitted_video_count + omitted_other_media_count;
    MediaCapabilityProjection {
        messages: projected_messages,
        omitted_image_count,
        omitted_media_count,
        omitted_pdf_count,
        omitted_video_count,
        retained_media_count,
    }
}

/// The `options` of [`log_media_capability_projection`].
#[derive(Debug, Clone, Copy)]
pub struct LogMediaCapabilityProjectionOptions<'a> {
    /// The log event.
    pub event: &'a str,
    /// The log message.
    pub message: &'a str,
    /// The model, `provider/model`.
    pub model: &'a str,
}

/// `logMediaCapabilityProjection`: a debug record when media was replaced.
pub fn log_media_capability_projection(
    logger: Option<&dyn Logger>,
    trace_context: &TraceContext,
    projection: &MediaCapabilityProjection,
    options: LogMediaCapabilityProjectionOptions<'_>,
) {
    if projection.omitted_media_count == 0 {
        return;
    }
    let Some(logger) = logger else {
        return;
    };
    let mut context = trace_context_to_log_context(trace_context);
    context.event = Some(options.event.to_string());
    context
        .extra
        .insert("model".to_string(), json!(options.model));
    context.module = Some("core.runtime".to_string());
    context.extra.insert(
        "omittedImageCount".to_string(),
        json!(projection.omitted_image_count),
    );
    context.extra.insert(
        "omittedMediaCount".to_string(),
        json!(projection.omitted_media_count),
    );
    context.extra.insert(
        "omittedPdfCount".to_string(),
        json!(projection.omitted_pdf_count),
    );
    context.extra.insert(
        "omittedVideoCount".to_string(),
        json!(projection.omitted_video_count),
    );
    context.extra.insert(
        "retainedMediaCount".to_string(),
        json!(projection.retained_media_count),
    );
    context.status = Some(LogStatus::Completed);
    logger.debug(options.message, Some(&context));
}

/// `unsupportedMediaReplacement`: the placeholder text of a block the format cannot read.
fn unsupported_media_replacement(
    block: &ModelMessageContentBlock,
    input_format: &ModelInputFormat,
) -> Option<ModelMessageContentBlock> {
    let unsupported_kind = get_unsupported_model_input_media_kind(block, input_format)?;
    Some(ModelMessageContentBlock::Text(ModelTextContentBlock {
        text: create_unsupported_model_input_media_text(block, unsupported_kind),
    }))
}

/// `countProviderVisibleMedia`.
fn count_provider_visible_media(messages: &[ModelInputMessage]) -> i64 {
    messages
        .iter()
        .map(|message| match &message.content {
            ModelMessageContent::Blocks(blocks) => blocks
                .iter()
                .filter(|block| is_provider_visible_model_input_media_block(block))
                .count(),
            ModelMessageContent::Text(_) => 0,
        })
        .map(|count| i64::try_from(count).unwrap_or(i64::MAX))
        .sum()
}

/// `cloneContentBlock`: a copy of the block (and of its source).
fn clone_content_block(block: &ModelMessageContentBlock) -> ModelMessageContentBlock {
    block.clone()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_contracts::model::ModelMessageRole;

    use super::*;

    fn format(image: bool, video: bool, pdf: bool) -> ModelInputFormat {
        ModelInputFormat {
            supports_text: true,
            supports_image: image,
            supports_video: video,
            supports_audio: false,
            supports_pdf: pdf,
        }
    }

    fn user(content: Value) -> ModelInputMessage {
        serde_json::from_value(json!({"role": "user", "content": content})).expect("a message")
    }

    fn content_json(message: &ModelInputMessage) -> Value {
        serde_json::to_value(&message.content).expect("content serializes")
    }

    // Ported from tests/media-capability.test.ts.

    #[test]
    fn replaces_user_image_blocks_when_images_are_unsupported() {
        let messages = vec![user(json!([
            {"type": "text", "text": "describe this"},
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,aW1hZ2U=",
             "source": {"id": "image-1", "kind": "inline", "placeholder": "[image #1]"}},
        ]))];
        let result =
            project_messages_for_input_format(messages.clone(), &format(false, true, true));
        assert_eq!(result.omitted_media_count, 1);
        assert_eq!(result.omitted_image_count, 1);
        assert_eq!(result.retained_media_count, 0);
        assert_ne!(result.messages, messages);
        assert_eq!(
            content_json(&result.messages[0]),
            json!([
                {"type": "text", "text": "describe this"},
                {"type": "text", "text": "[Attached image/png: [image #1]]\n[Media omitted from provider request because the selected model does not support image input.]"},
            ])
        );
        assert_eq!(result.messages[0].role, ModelMessageRole::User);
    }

    #[test]
    fn keeps_image_blocks_when_support_is_enabled() {
        let messages = vec![user(json!([
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,aW1hZ2U="},
        ]))];
        let result = project_messages_for_input_format(messages.clone(), &format(true, true, true));
        assert_eq!(result.messages, messages);
    }

    #[test]
    fn replaces_pdf_file_data_when_pdf_is_unsupported() {
        let messages = vec![user(json!([
            {"type": "file", "mediaType": "application/pdf", "name": "report.pdf", "dataUrl": "data:application/pdf;base64,cGRm"},
        ]))];
        let result = project_messages_for_input_format(messages, &format(true, true, false));
        assert_eq!(result.omitted_pdf_count, 1);
        assert_eq!(
            content_json(&result.messages[0]),
            json!([{"type": "text", "text": "[Attached application/pdf: report.pdf]\n[Media omitted from provider request because the selected model does not support PDF input.]"}])
        );
    }

    #[test]
    fn replaces_video_file_data_when_video_is_unsupported() {
        let messages = vec![user(json!([
            {"type": "file", "mediaType": "video/mp4", "name": "demo.mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8="},
        ]))];
        let result = project_messages_for_input_format(messages, &format(true, false, true));
        assert_eq!(result.omitted_media_count, 1);
        assert_eq!(result.retained_media_count, 0);
        assert_eq!(
            content_json(&result.messages[0]),
            json!([{"type": "text", "text": "[Attached video/mp4: demo.mp4]\n[Media omitted from provider request because the selected model does not support video input.]"}])
        );
    }

    #[test]
    fn replaces_pdf_file_data_when_extracted_text_is_empty() {
        let messages = vec![user(json!([
            {"type": "file", "mediaType": "application/pdf", "name": "empty-text.pdf", "dataUrl": "data:application/pdf;base64,cGRm", "text": ""},
        ]))];
        let result = project_messages_for_input_format(messages, &format(true, true, false));
        assert_eq!(result.omitted_pdf_count, 1);
        assert_eq!(result.retained_media_count, 0);
        assert_eq!(
            content_json(&result.messages[0]),
            json!([{"type": "text", "text": "[Attached application/pdf: empty-text.pdf]\n[Media omitted from provider request because the selected model does not support PDF input.]"}])
        );
    }

    #[test]
    fn counts_stripped_video_blocks() {
        let messages = vec![user(json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8="},
        ]))];
        let result = project_messages_for_input_format(messages, &format(true, false, true));
        assert_eq!(result.omitted_media_count, 1);
        assert_eq!(result.omitted_video_count, 1);
        assert_eq!(result.retained_media_count, 0);
        let printed = serde_json::to_string(&result.messages).expect("messages serialize");
        assert!(!printed.contains("\"type\":\"video\""));
    }
}
