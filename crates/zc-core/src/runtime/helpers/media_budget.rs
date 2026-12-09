//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/media-budget.ts`: the aggregate
//! media budget of one model request.
//!
//! Differences that the types force:
//! - `maxMediaBytes` is an `f64` (the original's `Number.isFinite` check needs one); byte counts
//!   are `i64` and are compared with it as `f64`, which is exact below 2^53 bytes.
//! - `latestRealUserMessageIndex` is an `i64`; the original's `Number.isInteger` check has no
//!   fractional input.
//! - A media block is keyed by its `(message index, block index)` pair, the original's
//!   `"message:block"` string.
//! - A Rust clone is a deep copy, so `cloneContentBlock` and the copies of `toolCalls` and
//!   `cacheControl` are `clone()`.

use std::collections::{BTreeSet, HashSet};

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::logging::logger::{LogStatus, Logger};
use zc_contracts::model::{
    ModelInputFormat, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock,
    ModelTextContentBlock, model_message_content_to_text,
};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_json::number::canonical;
use zc_shared::zcode_media_policy::MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE;

use super::conversation::find_latest_real_user_message_index;
use super::media_capability::{MediaCapabilityProjection, project_messages_for_input_format};
use super::official_cua_media::{
    official_cua_image_ref_indexes_for_unavailable_media, official_cua_raster_unavailable_block,
};

/// `DEFAULT_MODEL_REQUEST_MEDIA_BUDGET_BYTES`: a separate video budget cannot bound the request
/// total; every medium counts against 40 MiB by its encoded size, leaving room for the text. The
/// raw-byte limit of a single file belongs to the attachment input and Read layers.
pub const DEFAULT_MODEL_REQUEST_MEDIA_BUDGET_BYTES: i64 = 40 * 1024 * 1024;

/// `MediaBlockRef`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MediaBlockRef {
    block_index: usize,
    request_bytes: i64,
    message_index: usize,
    protected: bool,
}

/// `MediaBudgetProjection`.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaBudgetProjection {
    /// The messages within the budget.
    pub messages: Vec<ModelInputMessage>,
    /// Media replaced by text.
    pub omitted_media_count: i64,
    /// The bytes of the media kept.
    pub projected_media_bytes: i64,
    /// Media kept.
    pub retained_media_count: i64,
    /// The bytes of all media.
    pub total_media_bytes: i64,
}

/// `ModelMediaPolicyProjection`.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelMediaPolicyProjection {
    /// The capability stage.
    pub capability_projection: MediaCapabilityProjection,
    /// The budget stage.
    pub media_budget_projection: MediaBudgetProjection,
    /// The messages after both stages.
    pub messages: Vec<ModelInputMessage>,
}

/// `projectMessagesForModelMediaPolicy`: the capability stage, then the aggregate budget.
pub fn project_messages_for_model_media_policy(
    messages: Vec<ModelInputMessage>,
    input_format: &ModelInputFormat,
    latest_real_user_message_index: Option<i64>,
) -> Result<ModelMediaPolicyProjection, Box<CoreError>> {
    // The helper paths that call a Model directly once added only the capability stage and
    // missed the aggregate budget; both stages are chained at the same request policy boundary
    // so that a new consumer cannot assemble only half of them.
    let capability_projection = project_messages_for_input_format(messages, input_format);
    let media_budget_projection = project_messages_for_media_budget(
        capability_projection.messages.clone(),
        &MediaBudgetProjectionOptions {
            latest_real_user_message_index,
            ..MediaBudgetProjectionOptions::default()
        },
    )?;
    let messages = media_budget_projection.messages.clone();
    Ok(ModelMediaPolicyProjection {
        capability_projection,
        media_budget_projection,
        messages,
    })
}

/// `MediaBudgetProjectionOptions`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MediaBudgetProjectionOptions {
    /// `latestRealUserMessageIndex`.
    pub latest_real_user_message_index: Option<i64>,
    /// `maxMediaBytes`.
    pub max_media_bytes: Option<f64>,
    /// `preserveLatestUserMedia`.
    pub preserve_latest_user_media: Option<bool>,
}

/// `projectMessagesForMediaBudget`: the media of the latest real user message is protected;
/// older media is kept newest first while it fits, the rest becomes placeholder text.
pub fn project_messages_for_media_budget(
    messages: Vec<ModelInputMessage>,
    options: &MediaBudgetProjectionOptions,
) -> Result<MediaBudgetProjection, Box<CoreError>> {
    let max_media_bytes = options
        .max_media_bytes
        .unwrap_or(DEFAULT_MODEL_REQUEST_MEDIA_BUDGET_BYTES as f64);
    if !max_media_bytes.is_finite() || max_media_bytes < 0.0 {
        let mut context = Map::new();
        context.insert("maxMediaBytes".to_string(), number_value(max_media_bytes));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Invalid model request media budget",
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    let latest_user_index = if options.preserve_latest_user_media == Some(false) {
        -1
    } else {
        resolve_latest_real_user_message_index(&messages, options.latest_real_user_message_index)
    };
    let media_blocks = collect_media_blocks(&messages, latest_user_index);
    let total_media_bytes = sum_media_bytes(media_blocks.iter());

    if total_media_bytes as f64 <= max_media_bytes {
        return Ok(MediaBudgetProjection {
            messages,
            omitted_media_count: 0,
            projected_media_bytes: total_media_bytes,
            retained_media_count: media_blocks.len() as i64,
            total_media_bytes,
        });
    }

    let protected_media_bytes =
        sum_media_bytes(media_blocks.iter().filter(|block| block.protected));
    if protected_media_bytes as f64 > max_media_bytes {
        let error_code = MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE;
        let mut context = Map::new();
        context.insert("code".to_string(), json!(error_code));
        context.insert("maxMediaBytes".to_string(), number_value(max_media_bytes));
        context.insert(
            "protectedMediaBytes".to_string(),
            json!(protected_media_bytes),
        );
        context.insert("totalMediaBytes".to_string(), json!(total_media_bytes));
        let mut error = create_core_error(
            CoreErrorType::InvalidInput,
            "Current attachments are too large to send. Remove or compress attachments and try again.",
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        );
        // Across processes a generic INVALID_INPUT loses the localized meaning; the request
        // total error carries the shared attachment code, so that a PDF or mixed attachment is
        // not reported as an image or video error.
        error.code = error_code.to_string();
        return Err(Box::new(error));
    }

    let mut retained_keys: HashSet<(usize, usize)> = media_blocks
        .iter()
        .filter(|block| block.protected)
        .map(media_key)
        .collect();
    let mut remaining_bytes = max_media_bytes - protected_media_bytes as f64;
    let mut historical_media: Vec<&MediaBlockRef> = media_blocks
        .iter()
        .filter(|block| !block.protected)
        .collect();
    historical_media.sort_by(|left, right| {
        right
            .message_index
            .cmp(&left.message_index)
            .then(right.block_index.cmp(&left.block_index))
    });
    for media in historical_media {
        if media.request_bytes as f64 > remaining_bytes {
            continue;
        }
        retained_keys.insert(media_key(media));
        remaining_bytes -= media.request_bytes as f64;
    }

    let messages_with_budget: Vec<ModelInputMessage> = messages
        .into_iter()
        .enumerate()
        .map(|(message_index, message)| ModelInputMessage {
            content: project_content(message.content.clone(), message_index, &retained_keys),
            ..message
        })
        .collect();
    let retained_media_count = retained_keys.len() as i64;

    Ok(MediaBudgetProjection {
        messages: messages_with_budget,
        omitted_media_count: media_blocks.len() as i64 - retained_media_count,
        projected_media_bytes: sum_media_bytes(
            media_blocks
                .iter()
                .filter(|block| retained_keys.contains(&media_key(block))),
        ),
        retained_media_count,
        total_media_bytes,
    })
}

/// `resolveLatestRealUserMessageIndex`: `cacheControl` is now a provider cache marker; the
/// identity of the latest real user comes from the request-local index the provider projection
/// passes; -1 says there is no real user, and only a missing index falls back to the text
/// heuristic.
fn resolve_latest_real_user_message_index(
    messages: &[ModelInputMessage],
    latest_real_user_message_index: Option<i64>,
) -> i64 {
    if let Some(index) = latest_real_user_message_index
        && index >= -1
        && index < messages.len() as i64
    {
        return index;
    }
    find_latest_real_user_message_index(messages)
}

/// The `options` of [`log_media_budget_projection`].
#[derive(Debug, Clone, Copy)]
pub struct LogMediaBudgetProjectionOptions<'a> {
    /// The log event.
    pub event: &'a str,
    /// The log message.
    pub message: &'a str,
}

/// `logMediaBudgetProjection`: a debug record when media was omitted.
pub fn log_media_budget_projection(
    logger: Option<&dyn Logger>,
    trace_context: &TraceContext,
    projection: &MediaBudgetProjection,
    options: LogMediaBudgetProjectionOptions<'_>,
) {
    if projection.omitted_media_count == 0 {
        return;
    }
    let Some(logger) = logger else {
        return;
    };
    let mut context = trace_context_to_log_context(trace_context);
    context.event = Some(options.event.to_string());
    context.module = Some("core.runtime".to_string());
    context.status = Some(LogStatus::Completed);
    context.extra.insert(
        "omittedMediaCount".to_string(),
        json!(projection.omitted_media_count),
    );
    context.extra.insert(
        "projectedMediaBytes".to_string(),
        json!(projection.projected_media_bytes),
    );
    context.extra.insert(
        "retainedMediaCount".to_string(),
        json!(projection.retained_media_count),
    );
    context.extra.insert(
        "totalMediaBytes".to_string(),
        json!(projection.total_media_bytes),
    );
    logger.debug(options.message, Some(&context));
}

/// `collectMediaBlocks`.
fn collect_media_blocks(
    messages: &[ModelInputMessage],
    latest_user_index: i64,
) -> Vec<MediaBlockRef> {
    let mut media_blocks = Vec::new();
    for (message_index, message) in messages.iter().enumerate() {
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        for (block_index, block) in blocks.iter().enumerate() {
            let request_bytes = media_request_bytes(block);
            if request_bytes == 0 {
                continue;
            }
            media_blocks.push(MediaBlockRef {
                block_index,
                request_bytes,
                message_index,
                protected: message_index as i64 == latest_user_index,
            });
        }
    }
    media_blocks
}

/// `projectContent`.
fn project_content(
    content: ModelMessageContent,
    message_index: usize,
    retained_keys: &HashSet<(usize, usize)>,
) -> ModelMessageContent {
    let ModelMessageContent::Blocks(blocks) = content else {
        return content;
    };

    let mut omitted_block_indexes = BTreeSet::new();
    for (block_index, block) in blocks.iter().enumerate() {
        if media_request_bytes(block) == 0 {
            continue;
        }
        if !retained_keys.contains(&(message_index, block_index)) {
            omitted_block_indexes.insert(block_index);
        }
    }

    let paired_text_indexes =
        official_cua_image_ref_indexes_for_unavailable_media(&blocks, &omitted_block_indexes);

    ModelMessageContent::Blocks(
        blocks
            .iter()
            .enumerate()
            .map(|(block_index, block)| {
                if paired_text_indexes.contains(&block_index) {
                    return ModelMessageContentBlock::Text(ModelTextContentBlock {
                        text: String::new(),
                    });
                }
                if media_request_bytes(block) == 0 {
                    return block.clone();
                }
                if retained_keys.contains(&(message_index, block_index)) {
                    return block.clone();
                }
                if paired_text_indexes.contains(&(block_index + 1)) {
                    official_cua_raster_unavailable_block()
                } else {
                    media_omitted_text_block(block)
                }
            })
            .collect(),
    )
}

/// `mediaRequestBytes`: the UTF-8 bytes of a media block's data URL, 0 for other blocks.
fn media_request_bytes(block: &ModelMessageContentBlock) -> i64 {
    match block {
        ModelMessageContentBlock::Image(block) => block.data_url.len() as i64,
        ModelMessageContentBlock::Video(block) => block.data_url.len() as i64,
        ModelMessageContentBlock::File(block) => match (&block.data_url, &block.text) {
            (Some(data_url), text)
                if !data_url.is_empty() && text.as_deref().is_none_or(str::is_empty) =>
            {
                data_url.len() as i64
            }
            _ => 0,
        },
        _ => 0,
    }
}

/// `mediaOmittedTextBlock`.
fn media_omitted_text_block(block: &ModelMessageContentBlock) -> ModelMessageContentBlock {
    let text = model_message_content_to_text(&ModelMessageContent::Blocks(vec![block.clone()]));
    let placeholder = if text.is_empty() {
        "[Attached media]".to_string()
    } else {
        text
    };
    ModelMessageContentBlock::Text(ModelTextContentBlock {
        text: format!(
            "{placeholder}\n[Media omitted from provider request to keep the request body under the configured media budget.]"
        ),
    })
}

/// `sumMediaBytes`.
fn sum_media_bytes<'a>(media_blocks: impl Iterator<Item = &'a MediaBlockRef>) -> i64 {
    media_blocks.map(|block| block.request_bytes).sum()
}

/// `mediaKey`.
fn media_key(input: &MediaBlockRef) -> (usize, usize) {
    (input.message_index, input.block_index)
}

/// A JS number in JSON (integer-valued numbers in their integer form; a non-finite number is
/// `null`, as `JSON.stringify` prints it).
fn number_value(value: f64) -> Value {
    canonical(value).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn messages() -> Vec<ModelInputMessage> {
        serde_json::from_value(json!([
            { "role": "user", "content": [
                { "type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,AAAA" },
                { "type": "text", "text": "first" }
            ] },
            { "role": "assistant", "content": "ok" },
            { "role": "user", "content": [
                { "type": "text", "text": "second" },
                { "type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,CCCCCCCC" }
            ] }
        ]))
        .expect("model messages")
    }

    fn omitted() -> Value {
        json!({ "type": "text", "text": "[Attached image/png]\n[Media omitted from provider request to keep the request body under the configured media budget.]" })
    }

    fn summary(projection: &MediaBudgetProjection) -> Value {
        json!({
            "messages": projection.messages,
            "omittedMediaCount": projection.omitted_media_count,
            "projectedMediaBytes": projection.projected_media_bytes,
            "retainedMediaCount": projection.retained_media_count,
            "totalMediaBytes": projection.total_media_bytes,
        })
    }

    fn options(max: f64) -> MediaBudgetProjectionOptions {
        MediaBudgetProjectionOptions {
            max_media_bytes: Some(max),
            ..MediaBudgetProjectionOptions::default()
        }
    }

    // Expected values: lanes/t6/run5_probe.ts, rows "budget ...".
    #[test]
    fn keeps_the_latest_user_media_and_omits_older_media() {
        let original = serde_json::to_value(messages()).expect("json");
        let fits = project_messages_for_media_budget(messages(), &options(1000.0)).expect("fits");
        assert_eq!(
            summary(&fits),
            json!({ "messages": original, "omittedMediaCount": 0, "projectedMediaBytes": 56, "retainedMediaCount": 2, "totalMediaBytes": 56 })
        );

        let mut first_omitted = original.clone();
        first_omitted[0]["content"][0] = omitted();
        let expected = json!({ "messages": first_omitted, "omittedMediaCount": 1, "projectedMediaBytes": 30, "retainedMediaCount": 1, "totalMediaBytes": 56 });
        let omit = project_messages_for_media_budget(messages(), &options(40.0)).expect("omit");
        assert_eq!(summary(&omit), expected);
        let no_protect = project_messages_for_media_budget(
            messages(),
            &MediaBudgetProjectionOptions {
                preserve_latest_user_media: Some(false),
                ..options(40.0)
            },
        )
        .expect("no protect");
        assert_eq!(summary(&no_protect), expected);

        let mut last_omitted = original;
        last_omitted[2]["content"][1] = omitted();
        let index_zero = project_messages_for_media_budget(
            messages(),
            &MediaBudgetProjectionOptions {
                latest_real_user_message_index: Some(0),
                ..options(40.0)
            },
        )
        .expect("index 0");
        assert_eq!(
            summary(&index_zero),
            json!({ "messages": last_omitted, "omittedMediaCount": 1, "projectedMediaBytes": 26, "retainedMediaCount": 1, "totalMediaBytes": 56 })
        );
    }

    #[test]
    fn errors_of_the_budget() {
        let error = project_messages_for_media_budget(messages(), &options(10.0))
            .expect_err("protected media too large");
        assert_eq!(error.code, "MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE");
        assert_eq!(
            error.message,
            "Current attachments are too large to send. Remove or compress attachments and try again."
        );
        assert_eq!(
            Value::Object(error.context.clone().expect("context")),
            json!({ "code": "MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE", "maxMediaBytes": 10, "protectedMediaBytes": 30, "totalMediaBytes": 56 })
        );

        let error = project_messages_for_media_budget(messages(), &options(-1.0))
            .expect_err("invalid budget");
        assert_eq!(error.code, "CONFIGURATION_ERROR");
        assert_eq!(error.message, "Invalid model request media budget");
        assert_eq!(
            Value::Object(error.context.clone().expect("context")),
            json!({ "maxMediaBytes": -1 })
        );
    }
}
