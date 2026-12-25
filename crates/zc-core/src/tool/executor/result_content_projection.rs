//! Port of `apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts` (341
//! lines): the pieces of a tool result's model content that result serialization uses.
//!
//! Ported: `stringifyOutputForModel`, `stringifyModelContentForSerialization`,
//! `isEmptyModelContent`, `fitContentWithSuffix` (with `fitStringToBytes`).
//! Ported elsewhere: `appendHookToStringContent` and `projectHookAugmentedModelContent` stand
//! inside `append_hook_additional_contexts` of `super::result_serialization`.
//! Still open: `projectToolReferenceContent` (ToolSearch's `tool_reference` blocks), the official
//! CUA frame projection (`projectOfficialCuaStructuredContent`,
//! `OfficialCuaFrameContractError`), `appendHookToPersistedArtifactPreview`,
//! `appendHookWithoutReorderingStructuredContent` and `isPersistedArtifactPreview`: a search of
//! this crate found no function of these names; code under another name was not looked for.

use serde_json::Value;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, model_message_content_to_text,
};
use zc_contracts::tools::contract::ToolResultPreviewDirection;

use crate::tool::types::ToolEntry;

/// `stringifyOutputForModel`: the entry's formatter, else a string output itself, else its
/// JSON text.
pub fn stringify_output_for_model(output: &Value, entry: &ToolEntry) -> ModelMessageContent {
    if let Some(format) = &entry.format_model_content {
        return format(output);
    }
    match output {
        Value::String(text) => ModelMessageContent::Text(text.clone()),
        other => ModelMessageContent::Text(zc_json::stringify::to_string(other)),
    }
}

/// `stringifyModelContentForSerialization`.
pub fn stringify_model_content_for_serialization(content: &ModelMessageContent) -> String {
    match content {
        ModelMessageContent::Text(text) => text.clone(),
        blocks => model_message_content_to_text(blocks),
    }
}

/// `isEmptyModelContent`: a blank string (JavaScript `trim`), no blocks, or only blank text
/// blocks.
pub fn is_empty_model_content(content: &ModelMessageContent) -> bool {
    match content {
        ModelMessageContent::Text(text) => js_trim(text).is_empty(),
        ModelMessageContent::Blocks(blocks) => blocks.iter().all(|block| match block {
            ModelMessageContentBlock::Text(block) => js_trim(&block.text).is_empty(),
            _ => false,
        }),
    }
}

/// `fitContentWithSuffix`: `content` cut to the bytes `suffix` leaves of `max_bytes` (from the
/// end for `Tail`), then the suffix (itself cut to `max_bytes` from its head).
pub fn fit_content_with_suffix(
    content: &str,
    max_bytes: usize,
    suffix: &str,
    direction: ToolResultPreviewDirection,
) -> String {
    if max_bytes == 0 {
        return String::new();
    }
    let suffix_content = fit_string_to_bytes(suffix, max_bytes, ToolResultPreviewDirection::Head);
    let remaining = max_bytes.saturating_sub(suffix_content.len());
    if remaining == 0 {
        return suffix_content.to_string();
    }
    format!(
        "{}{suffix_content}",
        fit_string_to_bytes(content, remaining, direction)
    )
}

/// `fitStringToBytes`: the longest run of whole code points from the head (or the tail) whose
/// UTF-8 length is at most `max_bytes`.
pub fn fit_string_to_bytes(
    value: &str,
    max_bytes: usize,
    direction: ToolResultPreviewDirection,
) -> &str {
    if max_bytes == 0 {
        return "";
    }
    if value.len() <= max_bytes {
        return value;
    }
    match direction {
        ToolResultPreviewDirection::Head => {
            let mut end = max_bytes;
            while !value.is_char_boundary(end) {
                end -= 1;
            }
            &value[..end]
        }
        ToolResultPreviewDirection::Tail => {
            let mut start = value.len() - max_bytes;
            while !value.is_char_boundary(start) {
                start += 1;
            }
            &value[start..]
        }
    }
}

/// JavaScript's `String.prototype.trim` (its whitespace set).
fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}
