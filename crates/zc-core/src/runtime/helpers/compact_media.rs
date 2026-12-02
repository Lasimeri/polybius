//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact-media.ts`: a compaction
//! request retried without its media (images, videos and documents become placeholders).
//!
//! The messages are borrowed (the original takes a readonly array); an unchanged message is
//! returned as a copy, a changed one is rebuilt.

use std::collections::BTreeSet;

use serde_json::json;
use zc_contracts::logging::logger::{LogStatus, Logger};
use zc_contracts::model::{
    ModelFileContentBlock, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock,
    ModelTextContentBlock,
};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

use super::official_cua_media::{
    official_cua_image_ref_indexes_for_unavailable_media, official_cua_raster_unavailable_block,
};

/// `CompactMediaPlaceholderProjection`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactMediaPlaceholderProjection {
    /// The messages with placeholders.
    pub messages: Vec<ModelInputMessage>,
    /// How many media blocks were replaced.
    pub replaced_media_count: i64,
}

/// `projectCompactMediaForRetry`.
pub fn project_compact_media_for_retry(
    messages: &[ModelInputMessage],
) -> CompactMediaPlaceholderProjection {
    let mut replaced_media_count = 0;
    let projected_messages = messages
        .iter()
        .map(|message| {
            let (content, replaced) = project_compact_content(&message.content);
            replaced_media_count += replaced;
            if replaced == 0 {
                return message.clone();
            }

            ModelInputMessage {
                content,
                ..message.clone()
            }
        })
        .collect();

    CompactMediaPlaceholderProjection {
        messages: projected_messages,
        replaced_media_count,
    }
}

/// `logCompactMediaRetryProjection`: a debug record when media was replaced.
pub fn log_compact_media_retry_projection(
    logger: Option<&dyn Logger>,
    trace_context: &TraceContext,
    projection: &CompactMediaPlaceholderProjection,
) {
    if projection.replaced_media_count == 0 {
        return;
    }
    let Some(logger) = logger else {
        return;
    };
    let mut context = trace_context_to_log_context(trace_context);
    context.event = Some("compact.request.media_placeholder_projection".to_string());
    context.module = Some("core.runtime".to_string());
    context.extra.insert(
        "replacedMediaCount".to_string(),
        json!(projection.replaced_media_count),
    );
    context.status = Some(LogStatus::Completed);
    logger.debug(
        "Compact request media replaced with placeholders",
        Some(&context),
    );
}

/// `projectCompactContent`: the content with placeholders and how many blocks were replaced.
fn project_compact_content(content: &ModelMessageContent) -> (ModelMessageContent, i64) {
    let ModelMessageContent::Blocks(blocks) = content else {
        return (content.clone(), 0);
    };

    let mut replaced_indexes = BTreeSet::new();
    let mut projected_blocks: Vec<ModelMessageContentBlock> = blocks
        .iter()
        .enumerate()
        .map(|(block_index, block)| {
            let (projected_block, replaced) = project_compact_block(block);
            if replaced {
                replaced_indexes.insert(block_index);
            }
            projected_block
        })
        .collect();

    let image_ref_indexes =
        official_cua_image_ref_indexes_for_unavailable_media(blocks, &replaced_indexes);
    for image_ref_index in image_ref_indexes {
        projected_blocks[image_ref_index - 1] = official_cua_raster_unavailable_block();
        projected_blocks[image_ref_index] = ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: String::new(),
        });
    }

    let replaced = i64::try_from(replaced_indexes.len()).unwrap_or(i64::MAX);
    if replaced_indexes.is_empty() {
        (content.clone(), replaced)
    } else {
        (ModelMessageContent::Blocks(projected_blocks), replaced)
    }
}

/// `projectCompactBlock`: the block or its placeholder, and whether it was replaced.
fn project_compact_block(block: &ModelMessageContentBlock) -> (ModelMessageContentBlock, bool) {
    match block {
        ModelMessageContentBlock::Image(_) => (compact_placeholder_block("[image]"), true),
        // A video means the same as an image or document: a retry that kept it would send its
        // large base64 body again, against the purpose of the placeholder projection.
        ModelMessageContentBlock::Video(_) => (compact_placeholder_block("[video]"), true),
        ModelMessageContentBlock::File(file) if is_compact_document_media(file) => {
            (compact_placeholder_block("[document]"), true)
        }
        _ => (clone_compact_block(block), false),
    }
}

/// `isCompactDocumentMedia`: a file without extracted text that carries data or a URI.
fn is_compact_document_media(block: &ModelFileContentBlock) -> bool {
    if block.text.as_deref().is_some_and(|text| !text.is_empty()) {
        return false;
    }
    block
        .data_url
        .as_deref()
        .is_some_and(|data_url| !data_url.is_empty())
        || block.uri.as_deref().is_some_and(|uri| !uri.is_empty())
}

/// `compactPlaceholderBlock`.
fn compact_placeholder_block(text: &str) -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(ModelTextContentBlock {
        text: text.to_string(),
    })
}

/// `cloneCompactBlock`.
fn clone_compact_block(block: &ModelMessageContentBlock) -> ModelMessageContentBlock {
    block.clone()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn media_becomes_placeholders() {
        let messages: Vec<ModelInputMessage> = serde_json::from_value(json!([
            {"role": "system", "content": "sys"},
            {"role": "user", "content": [
                {"type": "text", "text": "look"},
                {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,aGk="},
                {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,aGk="},
                {"type": "file", "mediaType": "application/pdf", "dataUrl": "data:application/pdf;base64,aGk="},
                {"type": "file", "mediaType": "text/plain", "uri": "file:///x", "text": "body"},
                {"type": "file", "mediaType": "application/pdf", "uri": "zcode-artifact://doc"},
                {"type": "file", "mediaType": "application/pdf", "name": "empty"},
            ]},
            {"role": "assistant", "content": [{"type": "text", "text": "ok"}]},
        ]))
        .expect("messages");
        let projection = project_compact_media_for_retry(&messages);
        assert_eq!(projection.replaced_media_count, 4);
        assert_eq!(
            serde_json::to_value(&projection.messages).expect("serializes"),
            json!([
                {"role": "system", "content": "sys"},
                {"role": "user", "content": [
                    {"type": "text", "text": "look"},
                    {"type": "text", "text": "[image]"},
                    {"type": "text", "text": "[video]"},
                    {"type": "text", "text": "[document]"},
                    {"type": "file", "mediaType": "text/plain", "uri": "file:///x", "text": "body"},
                    {"type": "text", "text": "[document]"},
                    {"type": "file", "mediaType": "application/pdf", "name": "empty"},
                ]},
                {"role": "assistant", "content": [{"type": "text", "text": "ok"}]},
            ])
        );
        assert_eq!(projection.messages[2], messages[2]);
    }
}
