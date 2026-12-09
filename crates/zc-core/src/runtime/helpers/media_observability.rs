//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/media-observability.ts`: debug
//! records of the resolved attachments of a turn and of the media of a model request.
//!
//! The summaries are JSON objects built in the original's key order; a key whose value is
//! `undefined` in the original is left out, as `JSON.stringify` leaves it out.

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_store_port::FilePartSource;
use zc_contracts::logging::logger::{LogStatus, Logger};
use zc_contracts::model::{ModelInputMessage, ModelMessageContent, ModelMessageContentBlock};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

use super::media_budget::MediaBudgetProjection;
use crate::runtime::types::ResolvedTurnAttachment;

const TURN_ATTACHMENTS_RESOLVED_EVENT: &str = "turn.attachments.resolved";
const MODEL_REQUEST_MEDIA_SUMMARY_EVENT: &str = "model.request.media_summary";
const MEDIA_BLOCK_PREVIEW_LIMIT: usize = 12;

/// `logResolvedTurnAttachments`.
pub fn log_resolved_turn_attachments(
    logger: Option<&dyn Logger>,
    trace_context: &TraceContext,
    attachments: &[ResolvedTurnAttachment],
) {
    if attachments.is_empty() {
        return;
    }

    let summaries: Vec<Map<String, Value>> = attachments
        .iter()
        .enumerate()
        .map(|(index, attachment)| summarize_resolved_turn_attachment(attachment, index))
        .collect();

    let Some(logger) = logger else {
        return;
    };
    let count_of = |block_type: &str| {
        summaries
            .iter()
            .filter(|summary| summary.get("contentBlockType") == Some(&json!(block_type)))
            .count()
    };
    let mut context = trace_context_to_log_context(trace_context);
    context
        .extra
        .insert("attachmentCount".to_string(), json!(attachments.len()));
    context.extra.insert(
        "attachmentContentBlockCounts".to_string(),
        Value::Object(count_by(&summaries, "contentBlockType")),
    );
    context.extra.insert(
        "attachments".to_string(),
        Value::Array(summaries.iter().cloned().map(Value::Object).collect()),
    );
    context.event = Some(TURN_ATTACHMENTS_RESOLVED_EVENT.to_string());
    context
        .extra
        .insert("fileAttachmentCount".to_string(), json!(count_of("file")));
    context
        .extra
        .insert("imageAttachmentCount".to_string(), json!(count_of("image")));
    context.module = Some("core.runtime".to_string());
    context.extra.insert(
        "resourceAttachmentCount".to_string(),
        json!(count_of("resource_link")),
    );
    context.status = Some(LogStatus::Completed);
    context.extra.insert(
        "textFallbackAttachmentCount".to_string(),
        json!(count_of("text")),
    );
    context
        .extra
        .insert("videoAttachmentCount".to_string(), json!(count_of("video")));
    logger.debug("Turn attachments resolved", Some(&context));
}

/// The `input` of [`log_model_request_media_summary`].
#[derive(Debug, Clone, Copy)]
pub struct LogModelRequestMediaSummaryInput<'a> {
    /// `incomingMessages`.
    pub incoming_messages: &'a [ModelInputMessage],
    /// `mediaProjection`.
    pub media_projection: &'a MediaBudgetProjection,
    /// `providerMessages`.
    pub provider_messages: &'a [ModelInputMessage],
}

/// `logModelRequestMediaSummary`.
pub fn log_model_request_media_summary(
    logger: Option<&dyn Logger>,
    trace_context: &TraceContext,
    input: LogModelRequestMediaSummaryInput<'_>,
) {
    let incoming_blocks = collect_media_block_summaries(input.incoming_messages);
    let provider_blocks = collect_media_block_summaries(input.provider_messages);
    if incoming_blocks.is_empty() && provider_blocks.is_empty() {
        return;
    }
    let Some(logger) = logger else {
        return;
    };
    let preview = |blocks: &[Map<String, Value>]| {
        Value::Array(
            blocks
                .iter()
                .take(MEDIA_BLOCK_PREVIEW_LIMIT)
                .cloned()
                .map(Value::Object)
                .collect(),
        )
    };

    let mut context = trace_context_to_log_context(trace_context);
    context.event = Some(MODEL_REQUEST_MEDIA_SUMMARY_EVENT.to_string());
    let extra = &mut context.extra;
    extra.insert(
        "incomingMediaBlockCount".to_string(),
        json!(incoming_blocks.len()),
    );
    extra.insert("incomingMediaBlocks".to_string(), preview(&incoming_blocks));
    extra.insert(
        "incomingMediaBlocksTruncated".to_string(),
        json!(incoming_blocks.len() > MEDIA_BLOCK_PREVIEW_LIMIT),
    );
    extra.insert(
        "omittedMediaCount".to_string(),
        json!(input.media_projection.omitted_media_count),
    );
    extra.insert(
        "projectedMediaBytes".to_string(),
        json!(input.media_projection.projected_media_bytes),
    );
    extra.insert(
        "providerMediaBlockCount".to_string(),
        json!(provider_blocks.len()),
    );
    extra.insert("providerMediaBlocks".to_string(), preview(&provider_blocks));
    extra.insert(
        "providerMediaBlocksTruncated".to_string(),
        json!(provider_blocks.len() > MEDIA_BLOCK_PREVIEW_LIMIT),
    );
    extra.insert(
        "retainedMediaCount".to_string(),
        json!(input.media_projection.retained_media_count),
    );
    extra.insert(
        "totalMediaBytes".to_string(),
        json!(input.media_projection.total_media_bytes),
    );
    context.module = Some("core.runtime".to_string());
    context.status = Some(LogStatus::Completed);
    logger.debug("Model request media summary", Some(&context));
}

/// `summarizeResolvedTurnAttachment`.
fn summarize_resolved_turn_attachment(
    attachment: &ResolvedTurnAttachment,
    index: usize,
) -> Map<String, Value> {
    let block = &attachment.content_block;
    let block_source = block_source(block);
    let metadata = &attachment.metadata;

    let mut summary = Map::new();
    summary.insert("contentBlockType".to_string(), json!(block_type(block)));
    summary.insert(
        "dataUrlBytes".to_string(),
        json!(content_block_data_url_bytes(block)),
    );
    insert_some(&mut summary, "errorCode", metadata.error_code.as_ref());
    insert_some(&mut summary, "filename", attachment.filename.as_ref());
    summary.insert(
        "hasArtifact".to_string(),
        json!(metadata.artifact_uri.is_some()),
    );
    summary.insert("index".to_string(), json!(index));
    insert_some(&mut summary, "mediaType", content_block_media_type(block));
    summary.insert("mime".to_string(), json!(attachment.mime));
    summary.insert(
        "payloadBytes".to_string(),
        json!(content_block_payload_bytes(block)),
    );
    let placeholder = block_source
        .and_then(|source| source.placeholder.clone())
        .or_else(|| attachment.source.as_ref().map(source_text_value));
    insert_some(&mut summary, "placeholder", placeholder.as_ref());
    insert_some(
        &mut summary,
        "recoverability",
        metadata.recoverability.as_ref(),
    );
    insert_some(&mut summary, "sizeBytes", metadata.size_bytes.as_ref());
    let source_kind = match block_source {
        Some(source) => serde_json::to_value(source.kind).ok(),
        None => attachment
            .source
            .as_ref()
            .map(|source| json!(source_type(source))),
    };
    if let Some(source_kind) = source_kind {
        summary.insert("sourceKind".to_string(), source_kind);
    }
    insert_some(&mut summary, "storageKind", metadata.storage_kind.as_ref());
    summary.insert(
        "urlKind".to_string(),
        json!(classify_attachment_url(&attachment.url)),
    );
    summary
}

/// `collectMediaBlockSummaries`.
fn collect_media_block_summaries(messages: &[ModelInputMessage]) -> Vec<Map<String, Value>> {
    let mut summaries = Vec::new();

    for (message_index, message) in messages.iter().enumerate() {
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        for (block_index, block) in blocks.iter().enumerate() {
            if !matches!(
                block,
                ModelMessageContentBlock::Image(_)
                    | ModelMessageContentBlock::File(_)
                    | ModelMessageContentBlock::Video(_)
            ) {
                continue;
            }
            let data_url_bytes = content_block_data_url_bytes(block);
            if data_url_bytes == 0 {
                continue;
            }
            let source = block_source(block);
            let mut summary = Map::new();
            summary.insert("blockIndex".to_string(), json!(block_index));
            summary.insert("blockType".to_string(), json!(block_type(block)));
            summary.insert("dataUrlBytes".to_string(), json!(data_url_bytes));
            summary.insert(
                "mediaType".to_string(),
                json!(content_block_media_type(block).map_or("unknown", String::as_str)),
            );
            summary.insert("messageIndex".to_string(), json!(message_index));
            insert_some(
                &mut summary,
                "placeholder",
                source.and_then(|source| source.placeholder.as_ref()),
            );
            insert_some(&mut summary, "role", Some(&message.role));
            if let Some(source) = source {
                insert_some(&mut summary, "sourceKind", Some(&source.kind));
            }
            summaries.push(summary);
        }
    }

    summaries
}

/// The `source` of a block that has one.
fn block_source(block: &ModelMessageContentBlock) -> Option<&zc_contracts::model::AttachmentRef> {
    match block {
        ModelMessageContentBlock::Image(block) => block.source.as_ref(),
        ModelMessageContentBlock::Video(block) => block.source.as_ref(),
        ModelMessageContentBlock::File(block) => block.source.as_ref(),
        _ => None,
    }
}

/// `block.type`.
fn block_type(block: &ModelMessageContentBlock) -> &'static str {
    match block {
        ModelMessageContentBlock::ToolReference(_) => "tool_reference",
        ModelMessageContentBlock::Text(_) => "text",
        ModelMessageContentBlock::Reasoning(_) => "reasoning",
        ModelMessageContentBlock::Image(_) => "image",
        ModelMessageContentBlock::Video(_) => "video",
        ModelMessageContentBlock::File(_) => "file",
        ModelMessageContentBlock::ResourceLink(_) => "resource_link",
    }
}

/// `contentBlockMediaType`.
fn content_block_media_type(block: &ModelMessageContentBlock) -> Option<&String> {
    match block {
        ModelMessageContentBlock::Image(block) => Some(&block.media_type),
        ModelMessageContentBlock::File(block) => Some(&block.media_type),
        ModelMessageContentBlock::Video(block) => Some(&block.media_type),
        _ => None,
    }
}

/// The data URL whose bytes count: images and videos, and a file with a data URL and no text.
fn counted_data_url(block: &ModelMessageContentBlock) -> Option<&str> {
    match block {
        ModelMessageContentBlock::Image(block) => Some(&block.data_url),
        ModelMessageContentBlock::Video(block) => Some(&block.data_url),
        ModelMessageContentBlock::File(block) => block
            .data_url
            .as_deref()
            .filter(|data_url| !data_url.is_empty())
            .filter(|_| block.text.as_deref().is_none_or(str::is_empty)),
        _ => None,
    }
}

/// `contentBlockPayloadBytes`.
fn content_block_payload_bytes(block: &ModelMessageContentBlock) -> usize {
    counted_data_url(block).map_or(0, base64_payload_bytes)
}

/// `contentBlockDataUrlBytes`.
fn content_block_data_url_bytes(block: &ModelMessageContentBlock) -> usize {
    counted_data_url(block).map_or(0, str::len)
}

/// `base64PayloadBytes`: the UTF-8 bytes after the first comma.
fn base64_payload_bytes(data_url: &str) -> usize {
    match data_url.find(',') {
        Some(comma_index) => data_url[comma_index + 1..].len(),
        None => 0,
    }
}

/// `classifyAttachmentUrl`.
fn classify_attachment_url(url: &str) -> &'static str {
    if url.is_empty() {
        return "empty";
    }
    if url.starts_with("zcode-artifact://") {
        return "artifact";
    }
    if url.starts_with("data:") {
        return "data-url";
    }
    "reference"
}

/// `countBy`: the count per value of `key`, in first-seen order.
fn count_by(values: &[Map<String, Value>], key: &str) -> Map<String, Value> {
    let mut counts = Map::new();
    for value in values {
        let Some(Value::String(count_key)) = value.get(key) else {
            continue;
        };
        let count = counts.get(count_key).and_then(Value::as_i64).unwrap_or(0) + 1;
        counts.insert(count_key.clone(), json!(count));
    }
    counts
}

/// `source.text.value` of a file part source.
fn source_text_value(source: &FilePartSource) -> String {
    match source {
        FilePartSource::File { text, .. }
        | FilePartSource::Symbol { text, .. }
        | FilePartSource::Resource { text, .. } => text.value.clone(),
    }
}

/// `source.type` of a file part source.
fn source_type(source: &FilePartSource) -> &'static str {
    match source {
        FilePartSource::File { .. } => "file",
        FilePartSource::Symbol { .. } => "symbol",
        FilePartSource::Resource { .. } => "resource",
    }
}

/// Inserts a value that is present (an `undefined` value is left out of the JSON).
fn insert_some<T: serde::Serialize>(map: &mut Map<String, Value>, key: &str, value: Option<&T>) {
    if let Some(value) = value.and_then(|value| serde_json::to_value(value).ok()) {
        map.insert(key.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn attachment(value: Value) -> ResolvedTurnAttachment {
        let block = serde_json::from_value(value["contentBlock"].clone()).expect("a block");
        ResolvedTurnAttachment {
            content_block: block,
            filename: value["filename"].as_str().map(str::to_string),
            metadata: serde_json::from_value(value["metadata"].clone()).expect("metadata"),
            mime: value["mime"].as_str().expect("mime").to_string(),
            source: serde_json::from_value(value["source"].clone()).expect("a source"),
            url: value["url"].as_str().expect("url").to_string(),
        }
    }

    fn sourced() -> Value {
        json!({ "type": "image", "mediaType": "image/jpeg", "dataUrl": "data:image/jpeg;base64,/9j/", "source": { "id": "a1", "kind": "inline", "placeholder": "[Image #1]" } })
    }

    fn file_block() -> Value {
        json!({ "type": "file", "mediaType": "application/pdf", "dataUrl": "data:application/pdf;base64,QUJD" })
    }

    // Expected values: lanes/t6/run5_probe.ts, rows "obs ...".
    #[test]
    fn summarizes_resolved_attachments() {
        let image = attachment(
            json!({ "contentBlock": sourced(), "mime": "image/jpeg", "url": "zcode-artifact://x", "filename": "a.jpg", "metadata": { "sizeBytes": 3, "artifactUri": "zcode-artifact://x", "storageKind": "artifact" } }),
        );
        assert_eq!(
            Value::Object(summarize_resolved_turn_attachment(&image, 0)),
            json!({"contentBlockType":"image","dataUrlBytes":27,"filename":"a.jpg","hasArtifact":true,"index":0,"mediaType":"image/jpeg","mime":"image/jpeg","payloadBytes":4,"placeholder":"[Image #1]","sizeBytes":3,"sourceKind":"inline","storageKind":"artifact","urlKind":"artifact"})
        );
        let text = attachment(
            json!({ "contentBlock": { "type": "text", "text": "body" }, "mime": "text/plain", "url": "data:text/plain;base64,Ym9keQ==", "source": { "type": "file", "path": "/w/a.txt", "text": { "value": "@a.txt", "start": 0, "end": 6 } }, "metadata": { "errorCode": "E1" } }),
        );
        assert_eq!(
            Value::Object(summarize_resolved_turn_attachment(&text, 1)),
            json!({"contentBlockType":"text","dataUrlBytes":0,"errorCode":"E1","hasArtifact":false,"index":1,"mime":"text/plain","payloadBytes":0,"placeholder":"@a.txt","sourceKind":"file","urlKind":"data-url"})
        );
        let file = attachment(
            json!({ "contentBlock": file_block(), "mime": "application/pdf", "url": "", "metadata": {} }),
        );
        assert_eq!(
            Value::Object(summarize_resolved_turn_attachment(&file, 2)),
            json!({"contentBlockType":"file","dataUrlBytes":32,"hasArtifact":false,"index":2,"mediaType":"application/pdf","mime":"application/pdf","payloadBytes":4,"urlKind":"empty"})
        );
    }

    #[test]
    fn collects_media_blocks_and_classifies_urls() {
        let mut extracted = file_block();
        extracted["text"] = json!("extracted");
        let messages: Vec<ModelInputMessage> = serde_json::from_value(json!([
            { "role": "user", "content": [sourced(), { "type": "text", "text": "t" }, file_block(), extracted] },
            { "role": "assistant", "content": "plain" }
        ]))
        .expect("messages");
        let summaries: Vec<Value> = collect_media_block_summaries(&messages)
            .into_iter()
            .map(Value::Object)
            .collect();
        assert_eq!(
            Value::Array(summaries),
            json!([{"blockIndex":0,"blockType":"image","dataUrlBytes":27,"mediaType":"image/jpeg","messageIndex":0,"placeholder":"[Image #1]","role":"user","sourceKind":"inline"},{"blockIndex":2,"blockType":"file","dataUrlBytes":32,"mediaType":"application/pdf","messageIndex":0,"role":"user"}])
        );
        let urls: Vec<&str> = ["", "zcode-artifact://a", "data:x", "https://a"]
            .into_iter()
            .map(classify_attachment_url)
            .collect();
        assert_eq!(urls, ["empty", "artifact", "data-url", "reference"]);
    }
}
