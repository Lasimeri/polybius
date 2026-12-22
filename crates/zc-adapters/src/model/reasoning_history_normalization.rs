//! Port of `apps/zcode-cli/packages/adapters/src/model/reasoning-history-normalization.ts`
//! (295 lines): structural clean-up of reasoning blocks in replayed history.
//!
//! Differences from the TypeScript: the functions return owned vectors; where the TypeScript
//! returns the same array to signal "unchanged", the Rust returns `None` for
//! `repair_reasoning_history_after_signature_rejection` by comparing the result with the input.
//! The thrown error is its JSON record (see `failure_inspection`).

use serde_json::{Map, Value};
use zc_contracts::model::index::{
    ModelId, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock, ModelMessageRole,
    ModelProviderId, ModelReasoningContentBlock, ModelTextContentBlock,
};
use zc_shared::model_provider_types::BUILTIN_MODEL_PROVIDER_IDS;

use super::failure_inspection::{get_status_code, unwrap_retry_error};

const EMPTY_ASSISTANT_CONTENT_FALLBACK: &str = "(no content)";
const REJECTED_REASONING_FALLBACK: &str = "[Thinking removed]";

/// Old history keeps the builtin identity while the current selection moved to the account
/// identity, and Individual/Team use different ids. Only reasoning replay recognises these
/// explicit identities of one service; selection and authentication are unchanged. (A provider
/// classification table: data, kept as data.)
fn reasoning_provider_groups() -> [[&'static str; 3]; 2] {
    [
        [
            "builtin:zai-coding-plan",
            BUILTIN_MODEL_PROVIDER_IDS.zai_individual_coding_plan,
            BUILTIN_MODEL_PROVIDER_IDS.zai_team_coding_plan,
        ],
        [
            "builtin:bigmodel-coding-plan",
            BUILTIN_MODEL_PROVIDER_IDS.bigmodel_individual_coding_plan,
            BUILTIN_MODEL_PROVIDER_IDS.bigmodel_team_coding_plan,
        ],
    ]
}

/// The model a request targets (`targetModel`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasoningTargetModel {
    /// The model id.
    pub model_id: ModelId,
    /// The provider id.
    pub provider_id: ModelProviderId,
}

fn text_block(text: &str) -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(
        serde_json::from_value::<ModelTextContentBlock>(serde_json::json!({ "text": text }))
            .expect("a text block with only text is a valid ModelTextContentBlock"),
    )
}

/// `normalizeReasoningHistory`.
pub fn normalize_reasoning_history(
    messages: &[ModelInputMessage],
    target_model: Option<&ReasoningTargetModel>,
) -> Vec<ModelInputMessage> {
    let compatible_history = remove_cross_model_reasoning(messages.to_vec(), target_model);
    let without_orphans = remove_reasoning_only_assistants(compatible_history);
    let without_trailing_reasoning = remove_trailing_reasoning(without_orphans);
    let without_whitespace_only = remove_whitespace_only_assistants(without_trailing_reasoning);
    repair_empty_assistant_content(without_whitespace_only)
}

/// `removeRejectedReasoning`.
pub fn remove_rejected_reasoning(messages: &[ModelInputMessage]) -> Vec<ModelInputMessage> {
    let filtered = filter_reasoning_blocks(messages.to_vec(), |block, _| {
        is_signed_or_redacted_reasoning(block)
    });
    let mut result = filtered.clone();
    for (index, message) in filtered.iter().enumerate() {
        if messages.get(index) == Some(message) {
            continue;
        }
        if message.role != ModelMessageRole::Assistant {
            continue;
        }
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        let mut content: Vec<ModelMessageContentBlock> = blocks
            .iter()
            .filter(|block| match block {
                ModelMessageContentBlock::Text(text) => !text.text.trim().is_empty(),
                _ => true,
            })
            .cloned()
            .collect();
        if !has_tool_calls(message)
            && content
                .iter()
                .all(|block| matches!(block, ModelMessageContentBlock::Reasoning(_)))
        {
            content.push(text_block(REJECTED_REASONING_FALLBACK));
        }
        result[index] = ModelInputMessage {
            content: ModelMessageContent::Blocks(content),
            ..message.clone()
        };
    }
    result
}

/// `repairReasoningHistoryAfterSignatureRejection`.
pub fn repair_reasoning_history_after_signature_rejection(
    projected_messages: &[ModelInputMessage],
    error: &Value,
) -> Option<Vec<ModelInputMessage>> {
    if !is_thinking_signature_rejection(error) {
        return None;
    }
    // The caller passes the copy the logical request entry already normalized; only the
    // signature-rejection clean-up runs here. Running the structural passes again would delete
    // the assistant placeholder just added and move turn boundaries.
    let repaired = remove_rejected_reasoning(projected_messages);
    if repaired.as_slice() == projected_messages {
        None
    } else {
        Some(repaired)
    }
}

/// `isThinkingSignatureRejection`.
pub fn is_thinking_signature_rejection(error: &Value) -> bool {
    let unwrapped = unwrap_retry_error(error);
    if get_status_code(unwrapped) != Some(400.0) {
        return false;
    }
    // The provider gives this 400 no code of its own; only the confirmed narrow texts match,
    // so other invalid_request errors are never taken as repairable history.
    let message = error_message(unwrapped).to_lowercase();
    if message.contains("signature in thinking block") {
        return true;
    }
    let names_thinking_block = message.contains("thinking block")
        || message.contains("`thinking`")
        || message.contains("redacted_thinking");
    let names_signature_failure =
        message.contains("cannot be modified") || message.contains("invalid signature");
    names_thinking_block && names_signature_failure
}

fn remove_cross_model_reasoning(
    messages: Vec<ModelInputMessage>,
    target_model: Option<&ReasoningTargetModel>,
) -> Vec<ModelInputMessage> {
    let Some(target) = target_model else {
        return messages;
    };
    filter_reasoning_blocks(messages, |block, message| {
        let (Some(provider_id), Some(model_id)) = (
            message.provider_id.as_ref().filter(|p| !p.is_empty()),
            message.model_id.as_ref().filter(|m| !m.is_empty()),
        ) else {
            return false;
        };
        if *model_id == target.model_id
            && are_reasoning_providers_compatible(provider_id, &target.provider_id)
        {
            return false;
        }
        is_signed_or_redacted_reasoning(block)
    })
}

fn are_reasoning_providers_compatible(source: &str, target: &str) -> bool {
    source == target
        || reasoning_provider_groups()
            .iter()
            .any(|group| group.contains(&source) && group.contains(&target))
}

fn filter_reasoning_blocks(
    mut messages: Vec<ModelInputMessage>,
    should_remove: impl Fn(&ModelReasoningContentBlock, &ModelInputMessage) -> bool,
) -> Vec<ModelInputMessage> {
    for message in &mut messages {
        if message.role != ModelMessageRole::Assistant {
            continue;
        }
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        let content: Vec<ModelMessageContentBlock> = blocks
            .iter()
            .filter(|block| match block {
                ModelMessageContentBlock::Reasoning(reasoning) => {
                    !should_remove(reasoning, message)
                }
                _ => true,
            })
            .cloned()
            .collect();
        if content.len() == blocks.len() {
            continue;
        }
        // Only reasoning blocks are filtered here; order and structure stay, structural repair
        // is a separate stage.
        message.content = ModelMessageContent::Blocks(content);
    }
    messages
}

fn all_reasoning(message: &ModelInputMessage) -> bool {
    match &message.content {
        ModelMessageContent::Blocks(blocks) if !blocks.is_empty() => blocks
            .iter()
            .all(|block| matches!(block, ModelMessageContentBlock::Reasoning(_))),
        _ => false,
    }
}

fn remove_reasoning_only_assistants(messages: Vec<ModelInputMessage>) -> Vec<ModelInputMessage> {
    messages
        .into_iter()
        .filter(|message| {
            message.role != ModelMessageRole::Assistant
                || has_tool_calls(message)
                || !all_reasoning(message)
        })
        .collect()
}

fn remove_trailing_reasoning(mut messages: Vec<ModelInputMessage>) -> Vec<ModelInputMessage> {
    let Some(last) = messages.last_mut() else {
        return messages;
    };
    if last.role != ModelMessageRole::Assistant {
        return messages;
    }
    if let ModelMessageContent::Blocks(blocks) = &mut last.content {
        while matches!(blocks.last(), Some(ModelMessageContentBlock::Reasoning(_))) {
            blocks.pop();
        }
    }
    messages
}

fn remove_whitespace_only_assistants(messages: Vec<ModelInputMessage>) -> Vec<ModelInputMessage> {
    let before = messages.len();
    let filtered: Vec<ModelInputMessage> = messages
        .into_iter()
        .filter(|message| {
            if message.role != ModelMessageRole::Assistant || has_tool_calls(message) {
                return true;
            }
            let ModelMessageContent::Blocks(blocks) = &message.content else {
                return true;
            };
            if blocks.is_empty() {
                return true;
            }
            !blocks.iter().all(|block| match block {
                ModelMessageContentBlock::Text(text) => {
                    let trimmed = text.text.trim();
                    trimmed.is_empty() || trimmed == EMPTY_ASSISTANT_CONTENT_FALLBACK
                }
                _ => false,
            })
        })
        .collect();
    if filtered.len() == before {
        return filtered;
    }
    merge_adjacent_user_messages(filtered)
}

fn repair_empty_assistant_content(mut messages: Vec<ModelInputMessage>) -> Vec<ModelInputMessage> {
    let count = messages.len();
    for message in messages.iter_mut().take(count.saturating_sub(1)) {
        let empty_blocks =
            matches!(&message.content, ModelMessageContent::Blocks(blocks) if blocks.is_empty());
        if message.role != ModelMessageRole::Assistant || !empty_blocks || has_tool_calls(message) {
            continue;
        }
        message.content =
            ModelMessageContent::Blocks(vec![text_block(EMPTY_ASSISTANT_CONTENT_FALLBACK)]);
    }
    messages
}

fn merge_adjacent_user_messages(messages: Vec<ModelInputMessage>) -> Vec<ModelInputMessage> {
    let mut result: Vec<ModelInputMessage> = Vec::new();
    for message in messages {
        let Some(previous) = result
            .last()
            .filter(|previous| can_merge_adjacent_user_messages(previous, &message))
        else {
            result.push(message);
            continue;
        };
        let mut merged: ModelInputMessage = serde_json::from_value(serde_json::json!({
            "role": "user",
            "content": ""
        }))
        .expect("a user message with string content is a valid ModelInputMessage");
        merged.content =
            ModelMessageContent::Blocks(merge_user_content(&previous.content, &message.content));
        merged.cache_control = message.cache_control.or(previous.cache_control);
        let last = result.len() - 1;
        result[last] = merged;
    }
    result
}

fn can_merge_adjacent_user_messages(
    previous: &ModelInputMessage,
    next: &ModelInputMessage,
) -> bool {
    if previous.role != ModelMessageRole::User || next.role != ModelMessageRole::User {
        return false;
    }
    !is_tool_result_user_message(previous) && !is_tool_result_user_message(next)
}

fn is_tool_result_user_message(message: &ModelInputMessage) -> bool {
    message.role == ModelMessageRole::User
        && (message.tool_call_id.as_ref().is_some_and(|s| !s.is_empty())
            || message.tool_name.as_ref().is_some_and(|s| !s.is_empty()))
}

fn merge_user_content(
    previous: &ModelMessageContent,
    next: &ModelMessageContent,
) -> Vec<ModelMessageContentBlock> {
    let mut previous_blocks = content_as_blocks(previous);
    let next_blocks = content_as_blocks(next);
    if matches!(next_blocks.first(), Some(ModelMessageContentBlock::Text(_)))
        && let Some(ModelMessageContentBlock::Text(last)) = previous_blocks.last_mut()
    {
        last.text.push('\n');
    }
    previous_blocks.extend(next_blocks);
    previous_blocks
}

fn content_as_blocks(content: &ModelMessageContent) -> Vec<ModelMessageContentBlock> {
    match content {
        ModelMessageContent::Text(text) => vec![text_block(text)],
        ModelMessageContent::Blocks(blocks) => blocks.clone(),
    }
}

fn is_signed_or_redacted_reasoning(block: &ModelReasoningContentBlock) -> bool {
    let anthropic = anthropic_options(block.provider_options.as_ref());
    anthropic
        .get("signature")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
        || anthropic.get("redactedData").is_some_and(Value::is_string)
}

fn has_tool_calls(message: &ModelInputMessage) -> bool {
    message.tool_calls.as_ref().is_some_and(|c| !c.is_empty())
}

fn anthropic_options(provider_options: Option<&Map<String, Value>>) -> Map<String, Value> {
    provider_options
        .and_then(|o| o.get("anthropic"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn error_message(error: &Value) -> String {
    match error {
        Value::Object(record) => match record.get("message") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        },
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn drops_orphan_and_trailing_reasoning_and_repairs_signature_rejection() {
        let messages: Vec<ModelInputMessage> = serde_json::from_value(json!([
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": [{"type": "reasoning", "text": "r"}]},
            {"role": "user", "content": "q2"},
            {"role": "assistant", "content": [
                {"type": "text", "text": "a"},
                {"type": "reasoning", "text": "r2"}
            ]}
        ]))
        .unwrap_or_default();
        let out = normalize_reasoning_history(&messages, None);
        assert_eq!(
            serde_json::to_string(&out).unwrap_or_default(),
            r#"[{"role":"user","content":"q"},{"role":"user","content":"q2"},{"role":"assistant","content":[{"type":"text","text":"a"}]}]"#
        );

        let signed: Vec<ModelInputMessage> = serde_json::from_value(json!([
            {"role": "assistant", "content": [{"type": "reasoning", "text": "r",
                "providerOptions": {"anthropic": {"signature": "s"}}}]}
        ]))
        .unwrap_or_default();
        let error = json!({"name": "AI_APICallError", "statusCode": 400,
            "message": "Invalid signature in thinking block"});
        let repaired = repair_reasoning_history_after_signature_rejection(&signed, &error);
        assert_eq!(
            serde_json::to_string(&repaired).unwrap_or_default(),
            r#"[{"role":"assistant","content":[{"type":"text","text":"[Thinking removed]"}]}]"#
        );
    }
}
