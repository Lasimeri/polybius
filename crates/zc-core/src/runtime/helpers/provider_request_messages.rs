//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/provider-request-messages.ts`: the
//! canonical history entries rendered as the messages of one provider request.
//!
//! Differences that the types force:
//! - The rendered messages are the contracts' `ModelInputMessage`: rendering is where the
//!   history's `modelCallWrapper` is turned back into the provider's tool name and the tool
//!   calls into `ModelToolCall`s, which is exactly that type.
//! - Entry identity is the explicit key of `provider_entry_origins`.
//! - The original's thrown `Error`s (an attachment source that is no reminder source, a reminder
//!   wrapping error) are `RuntimeError`s.
//! - `latestRealUserMessageIndex` is an `i64` (-1 means "no real user").

use std::collections::BTreeSet;

use zc_contracts::model::{
    ModelCacheControl, ModelCacheControlType, ModelInputMessage, ModelMessageContent,
    ModelMessageContentBlock, ModelMessageRole, ModelTextContentBlock,
};

use super::provider_entry_origins::{
    ProviderEntryOrigins, entry_metadata, is_presented_input, project_incoming_message_entries,
};
use super::provider_mid_conversation_system::{
    ProjectedRuntimeMessageEntry, is_tool_result_user_message, known_system_reminder_source,
    move_legacy_system_reminders_after_tool_result_run, project_mid_conversation_system_entries,
};
use crate::agent::message_history::{
    RuntimeMessageEntry, RuntimeMessageSource, RuntimeOwnMessageSource, clone_model_input_message,
    clone_model_message_content, to_model_tool_call,
};
use crate::runtime::types::RuntimeError;
use crate::system_reminder::source::{
    SystemReminderDeliveryChannel, SystemReminderProviderVisibility, SystemReminderSource,
    get_system_reminder_descriptor, is_mid_conversation_system_source,
    wrap_system_reminder_for_source,
};

/// `ProviderRequestMessageProjectionResult.diagnostics`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderRequestMessageProjectionDiagnostics {
    /// `bubbledAttachmentEntryCount`.
    pub bubbled_attachment_entry_count: usize,
    /// `latestRealUserMessageIndex`.
    pub latest_real_user_message_index: Option<i64>,
    /// `strippedRuntimeMetaCount`.
    pub stripped_runtime_meta_count: usize,
    /// `cacheControlIndex`.
    pub cache_control_index: Option<usize>,
}

/// `ProviderRequestMessageProjectionResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRequestMessageProjectionResult {
    /// `messages`.
    pub messages: Vec<ModelInputMessage>,
    /// `sourceEntries`: internal attribution only; runtime metadata never enters `messages`.
    pub source_entries: Vec<Option<RuntimeMessageEntry>>,
    /// `diagnostics`.
    pub diagnostics: ProviderRequestMessageProjectionDiagnostics,
}

/// Merging adjacent user messages is the Anthropic provider's serialization duty; the MCS and
/// provider projection stay provider-neutral so that OpenAI-compatible requests keep their
/// shape.
const ENABLE_MCS_ADJACENT_USER_MERGE: bool = false;
const TOOL_SEARCH_LOADED_MESSAGE: &str = "Tool loaded.";

/// State changes must keep their causal position relative to older target continuations.
const NON_BUBBLING_ATTACHMENT_SOURCES: [SystemReminderSource; 1] =
    [SystemReminderSource::GoalStateChange];

/// The `input` of [`build_provider_request_messages`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildProviderRequestMessagesInput<'a> {
    /// `entries`.
    pub entries: &'a [RuntimeMessageEntry],
    /// `applyCacheControl`.
    pub apply_cache_control: Option<bool>,
    /// `skipCacheWrite`.
    pub skip_cache_write: Option<bool>,
    /// `useMidConversationSystem`.
    pub use_mid_conversation_system: Option<bool>,
    /// `loadedToolCallIds`.
    pub loaded_tool_call_ids: Option<&'a BTreeSet<String>>,
}

/// `buildProviderRequestMessages`.
pub fn build_provider_request_messages(
    input: BuildProviderRequestMessagesInput<'_>,
) -> Result<ProviderRequestMessageProjectionResult, RuntimeError> {
    let use_mid_conversation_system = input.use_mid_conversation_system != Some(false);
    let mut origins = ProviderEntryOrigins::new();
    let reorder_result = reorder_attachment_like_entries(project_incoming_message_entries(
        input.entries,
        &mut origins,
    )?);
    let mid_system_entries = if use_mid_conversation_system {
        project_mid_conversation_system_entries(reorder_result.entries, &mut origins)?.entries
    } else {
        reorder_result.entries
    };
    let projected_entries = move_legacy_system_reminders_after_tool_result_run(mid_system_entries);
    // The media budget runs on provider-clean messages; the projected index of the latest real
    // user is taken before the metadata is stripped, so that a literal system-reminder typed by
    // the user is not taken for meta.
    let latest_real_user_message_index =
        find_latest_real_user_entry_index(&projected_entries, &origins);
    let rendered_messages = projected_entries
        .iter()
        .map(render_projected_entry_to_model_message)
        .collect::<Result<Vec<_>, _>>()?;
    let merge_result = if ENABLE_MCS_ADJACENT_USER_MERGE {
        merge_adjacent_user_messages(&rendered_messages)
    } else {
        append_tool_search_success_messages(&rendered_messages, input.loaded_tool_call_ids)
    };
    let mut messages = merge_result.messages;
    let mut source_entries: Vec<Option<RuntimeMessageEntry>> = vec![None; messages.len()];
    for (projected_index, &merged_index) in merge_result.index_map.iter().enumerate() {
        if source_entries[merged_index].is_some() {
            continue;
        }
        if let Some(entry) = projected_entries.get(projected_index) {
            source_entries[merged_index] = origins.representative(entry);
        }
    }
    let final_latest_real_user_message_index = if latest_real_user_message_index >= 0 {
        merge_result
            .index_map
            .get(latest_real_user_message_index as usize)
            .map_or(-1, |&index| index as i64)
    } else {
        -1
    };
    let cache_control_index = if input.apply_cache_control == Some(true) {
        finalize_latest_non_system_message_cache_control(
            &mut messages,
            input.skip_cache_write == Some(true),
        )
    } else {
        None
    };

    Ok(ProviderRequestMessageProjectionResult {
        messages,
        source_entries,
        diagnostics: ProviderRequestMessageProjectionDiagnostics {
            bubbled_attachment_entry_count: reorder_result.bubbled_attachment_entry_count,
            // The new marker can prove "no real user"; leaving the index out would make the
            // media budget guess the source from the user role again.
            latest_real_user_message_index: (final_latest_real_user_message_index >= 0
                || input.entries.iter().any(is_presented_input)
                || input
                    .loaded_tool_call_ids
                    .is_some_and(|ids| !ids.is_empty()))
            .then_some(final_latest_real_user_message_index),
            stripped_runtime_meta_count: input
                .entries
                .iter()
                .filter(|entry| entry_metadata(entry).is_some())
                .count(),
            cache_control_index,
        },
    })
}

/// `AttachmentReorderResult`.
struct AttachmentReorderResult {
    entries: Vec<ProjectedRuntimeMessageEntry>,
    bubbled_attachment_entry_count: usize,
}

/// `reorderAttachmentLikeEntries`: attachment-like reminders bubble up to the user input or
/// boundary before them.
fn reorder_attachment_like_entries(
    entries: Vec<ProjectedRuntimeMessageEntry>,
) -> AttachmentReorderResult {
    let mut result: Vec<ProjectedRuntimeMessageEntry> = Vec::new();
    let mut pending: Vec<ProjectedRuntimeMessageEntry> = Vec::new();
    let mut bubbled_attachment_entry_count = 0;

    for entry in entries.into_iter().rev() {
        if is_attachment_like_user_entry(&entry.entry) {
            pending.push(entry);
            continue;
        }

        let is_bubble_stop_entry = match &entry.entry {
            RuntimeMessageEntry::Attachment(_) => false,
            RuntimeMessageEntry::Message(message) => is_bubble_stop(&message.message),
        };
        if (is_presented_input(&entry.entry) || is_bubble_stop_entry) && !pending.is_empty() {
            bubbled_attachment_entry_count += pending.len();
            result.append(&mut pending);
        }
        result.push(entry);
    }

    if !pending.is_empty() {
        bubbled_attachment_entry_count += pending.len();
        result.append(&mut pending);
    }

    result.reverse();
    AttachmentReorderResult {
        entries: result,
        bubbled_attachment_entry_count,
    }
}

/// The descriptor test shared by both branches of `isAttachmentLikeUserEntry`.
fn is_bubbling_reminder_source(source: SystemReminderSource) -> bool {
    let descriptor = get_system_reminder_descriptor(source);
    if descriptor.channel == SystemReminderDeliveryChannel::HistoryContinuity {
        return false;
    }
    descriptor.is_meta
        && descriptor.provider_visibility == SystemReminderProviderVisibility::ProviderVisible
        && descriptor.channel != SystemReminderDeliveryChannel::ToolResult
        && descriptor.channel != SystemReminderDeliveryChannel::RealUser
}

/// `isAttachmentLikeUserEntry`.
fn is_attachment_like_user_entry(entry: &RuntimeMessageEntry) -> bool {
    if is_presented_input(entry) {
        return false;
    }
    let entry = match entry {
        RuntimeMessageEntry::Attachment(entry) => {
            let Some(source) = known_system_reminder_source(&entry.metadata.source) else {
                return false;
            };
            if NON_BUBBLING_ATTACHMENT_SOURCES.contains(&source) {
                return false;
            }
            return is_bubbling_reminder_source(source);
        }
        RuntimeMessageEntry::Message(entry) => entry,
    };

    if entry.message.role != ModelMessageRole::User {
        return false;
    }
    if is_tool_result_user_message(&entry.message) {
        return false;
    }
    let Some(source) = entry.metadata.as_ref().map(|metadata| &metadata.source) else {
        return false;
    };
    match source {
        RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::RealUser) => return false,
        RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::LegacySynthetic) => return true,
        _ => {}
    }
    let Some(source) = known_system_reminder_source(source) else {
        return false;
    };
    if is_mid_conversation_system_source(source) {
        return false;
    }
    is_bubbling_reminder_source(source)
}

/// `isBubbleStop`.
fn is_bubble_stop(message: &crate::agent::message_history::ModelInputMessage) -> bool {
    message.role == ModelMessageRole::System
        || message.role == ModelMessageRole::Assistant
        || message.role == ModelMessageRole::Tool
        || is_tool_result_user_message(message)
}

/// `renderProjectedEntryToModelMessage`.
fn render_projected_entry_to_model_message(
    entry: &ProjectedRuntimeMessageEntry,
) -> Result<ModelInputMessage, RuntimeError> {
    let entry = match &entry.entry {
        RuntimeMessageEntry::Attachment(entry) => {
            let Some(source) = known_system_reminder_source(&entry.metadata.source) else {
                let source = serde_json::to_value(entry.metadata.source)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default();
                return Err(RuntimeError::new(format!(
                    "Attachment source {source} is not a system reminder source"
                )));
            };
            // An incoming payload may contain closing tags too; it is escaped once at the
            // provider wrapping, and the canonical text stays unchanged.
            let content = wrap_system_reminder_for_source(source, &entry.content)
                .map_err(RuntimeError::new)?;
            return Ok(ModelInputMessage {
                role: ModelMessageRole::User,
                content: ModelMessageContent::Text(content),
                cache_control: entry.cache_control,
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
                is_error: None,
                provider_id: None,
                model_id: None,
            });
        }
        RuntimeMessageEntry::Message(entry) => entry,
    };
    let message = clone_model_input_message(&entry.message);
    // The internal history uses the target identity; only the provider render restores the
    // real model wrapper.
    let tool_name = match message.model_call_wrapper {
        Some(wrapper) => serde_json::to_value(wrapper)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string)),
        None => message.tool_name,
    };
    Ok(ModelInputMessage {
        role: message.role,
        content: message.content,
        cache_control: message.cache_control,
        tool_calls: message
            .tool_calls
            .map(|tool_calls| tool_calls.iter().map(to_model_tool_call).collect()),
        tool_call_id: message.tool_call_id,
        tool_name,
        is_error: message.is_error,
        provider_id: message.provider_id,
        model_id: message.model_id,
    })
}

/// `MessageMergeResult`.
struct MessageMergeResult {
    messages: Vec<ModelInputMessage>,
    index_map: Vec<usize>,
}

/// `mergeAdjacentUserMessages`.
fn merge_adjacent_user_messages(messages: &[ModelInputMessage]) -> MessageMergeResult {
    let mut merged: Vec<ModelInputMessage> = Vec::new();
    let mut index_map: Vec<usize> = Vec::with_capacity(messages.len());

    for message in messages {
        if let Some(previous) = merged.last_mut()
            && can_merge_adjacent_user_messages(previous, message)
        {
            *previous = merge_user_messages(previous, message);
            index_map.push(merged.len() - 1);
            continue;
        }

        index_map.push(merged.len());
        merged.push(message.clone());
    }

    MessageMergeResult {
        messages: merged,
        index_map,
    }
}

/// `appendToolSearchSuccessMessages`: the success notice is derived only in the final
/// projection; a batch of tool results stays contiguous and is not split by notices.
fn append_tool_search_success_messages(
    messages: &[ModelInputMessage],
    loaded_tool_call_ids: Option<&BTreeSet<String>>,
) -> MessageMergeResult {
    let Some(loaded_tool_call_ids) = loaded_tool_call_ids.filter(|ids| !ids.is_empty()) else {
        return MessageMergeResult {
            messages: messages.to_vec(),
            index_map: (0..messages.len()).collect(),
        };
    };
    let mut result: Vec<ModelInputMessage> = Vec::new();
    let mut index_map: Vec<usize> = Vec::new();
    let mut pending_loaded = 0;
    for (index, message) in messages.iter().enumerate() {
        index_map.push(result.len());
        result.push(message.clone());
        if message.role == ModelMessageRole::Tool
            && message
                .tool_call_id
                .as_ref()
                .is_some_and(|id| !id.is_empty() && loaded_tool_call_ids.contains(id))
        {
            pending_loaded += 1;
        }
        if messages.get(index + 1).map(|next| next.role) != Some(ModelMessageRole::Tool) {
            while pending_loaded > 0 {
                result.push(ModelInputMessage {
                    role: ModelMessageRole::User,
                    content: ModelMessageContent::Text(TOOL_SEARCH_LOADED_MESSAGE.to_string()),
                    cache_control: None,
                    tool_calls: None,
                    tool_call_id: None,
                    tool_name: None,
                    is_error: None,
                    provider_id: None,
                    model_id: None,
                });
                pending_loaded -= 1;
            }
        }
    }
    MessageMergeResult {
        messages: result,
        index_map,
    }
}

/// `toolCallId || toolName` of a user message (the contracts' message type).
fn is_tool_result_user_model_message(message: &ModelInputMessage) -> bool {
    message.role == ModelMessageRole::User
        && (message
            .tool_call_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
            || message
                .tool_name
                .as_deref()
                .is_some_and(|name| !name.is_empty()))
}

/// `canMergeAdjacentUserMessages`.
fn can_merge_adjacent_user_messages(
    previous: &ModelInputMessage,
    next: &ModelInputMessage,
) -> bool {
    if previous.role != ModelMessageRole::User || next.role != ModelMessageRole::User {
        return false;
    }
    !is_tool_result_user_model_message(previous) && !is_tool_result_user_model_message(next)
}

/// `mergeUserMessages`.
fn merge_user_messages(
    previous: &ModelInputMessage,
    next: &ModelInputMessage,
) -> ModelInputMessage {
    ModelInputMessage {
        role: ModelMessageRole::User,
        content: ModelMessageContent::Blocks(merge_user_content(&previous.content, &next.content)),
        cache_control: next.cache_control.or(previous.cache_control),
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

/// `mergeUserContent`.
fn merge_user_content(
    previous: &ModelMessageContent,
    next: &ModelMessageContent,
) -> Vec<ModelMessageContentBlock> {
    let mut previous_blocks = model_content_to_merge_blocks(previous);
    let next_blocks = model_content_to_merge_blocks(next);

    if matches!(next_blocks.first(), Some(ModelMessageContentBlock::Text(_)))
        && let Some(ModelMessageContentBlock::Text(previous_last)) = previous_blocks.last_mut()
    {
        previous_last.text.push('\n');
    }

    previous_blocks.extend(next_blocks);
    previous_blocks
}

/// `modelContentToMergeBlocks`.
fn model_content_to_merge_blocks(content: &ModelMessageContent) -> Vec<ModelMessageContentBlock> {
    match clone_model_message_content(content) {
        ModelMessageContent::Text(text) => {
            vec![ModelMessageContentBlock::Text(ModelTextContentBlock {
                text,
            })]
        }
        ModelMessageContent::Blocks(blocks) => blocks,
    }
}

/// `findLatestRealUserEntryIndex`.
fn find_latest_real_user_entry_index(
    entries: &[ProjectedRuntimeMessageEntry],
    origins: &ProviderEntryOrigins,
) -> i64 {
    entries
        .iter()
        .rposition(|entry| origins.has_real_user(entry))
        .map_or(-1, |index| index as i64)
}

/// `finalizeLatestNonSystemMessageCacheControl`: the marker on the latest non-system message;
/// with `skipCacheWrite` that message is no cache write breakpoint and the marker moves to the
/// real context before the compact prompt.
fn finalize_latest_non_system_message_cache_control(
    messages: &mut [ModelInputMessage],
    skip_cache_write: bool,
) -> Option<usize> {
    clear_non_system_message_cache_control(messages);

    let latest_index = find_previous_non_system_message_index(messages, messages.len() as i64 - 1)?;

    let cache_control_index = if skip_cache_write {
        find_previous_non_system_message_index(messages, latest_index as i64 - 1)?
    } else {
        latest_index
    };

    messages[cache_control_index].cache_control = Some(ModelCacheControl {
        type_: ModelCacheControlType::Ephemeral,
        ttl: None,
        scope: None,
    });
    Some(cache_control_index)
}

/// `findPreviousNonSystemMessageIndex`.
fn find_previous_non_system_message_index(
    messages: &[ModelInputMessage],
    start_index: i64,
) -> Option<usize> {
    let start = start_index.min(messages.len() as i64 - 1);
    if start < 0 {
        return None;
    }
    (0..=start as usize)
        .rev()
        .find(|&index| messages[index].role != ModelMessageRole::System)
}

/// `clearNonSystemMessageCacheControl`.
fn clear_non_system_message_cache_control(messages: &mut [ModelInputMessage]) {
    for message in messages {
        if message.role != ModelMessageRole::System {
            message.cache_control = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn entries() -> Vec<RuntimeMessageEntry> {
        serde_json::from_value(json!([
            {"message":{"role":"user","content":"q1"},"metadata":{"source":"real_user"}},
            {"message":{"role":"assistant","content":"","toolCalls":[{"id":"c1","name":"read","input":{}}]}},
            {"message":{"role":"tool","content":"out","toolCallId":"c1","toolName":"read"}},
            {"kind":"attachment","content":"hook body","metadata":{"source":"hook_context"}},
            {"message":{"role":"user","content":"q2"},"metadata":{"source":"real_user"}},
            {"kind":"attachment","content":"plan body","metadata":{"source":"plan_file_reference"}},
            {"message":{"role":"assistant","content":"a2"}},
            {"message":{"role":"user","content":"stop"},"metadata":{"source":"real_user","inputPresentation":"user_steer"}}
        ]))
        .expect("runtime entries")
    }

    fn user(content: &str) -> Value {
        json!({ "role": "user", "content": content })
    }

    fn reminder(body: &str) -> Value {
        user(&format!("<system-reminder>\n{body}\n</system-reminder>"))
    }

    fn steer() -> Value {
        reminder(
            "The user sent a new message while you were working:\nstop\n\nThis is how ZCode surfaces messages the user sends mid-turn \u{2014} within the running turn, often alongside the next tool result, rather than as a separate conversation turn. Address the message above as you continue this turn.",
        )
    }

    fn assistant_call() -> Value {
        json!({"role":"assistant","content":"","toolCalls":[{"id":"c1","name":"read","input":{}}]})
    }

    fn tool() -> Value {
        json!({"role":"tool","content":"out","toolCallId":"c1","toolName":"read"})
    }

    /// The source entry of each message, by the index of the input entry (`None` = undefined).
    fn sources(result: &ProviderRequestMessageProjectionResult) -> Vec<Option<usize>> {
        let entries = entries();
        result
            .source_entries
            .iter()
            .map(|source| {
                source.as_ref().map(|source| {
                    entries
                        .iter()
                        .position(|entry| entry == source)
                        .expect("a source is an input entry")
                })
            })
            .collect()
    }

    fn run(input: BuildProviderRequestMessagesInput<'_>) -> ProviderRequestMessageProjectionResult {
        build_provider_request_messages(input).expect("projection")
    }

    // Expected values: lanes/t6/run5_probe.ts, rows "provider ...".
    #[test]
    fn projects_entries_for_the_provider() {
        let entries = entries();
        let mcs = run(BuildProviderRequestMessagesInput {
            entries: &entries,
            use_mid_conversation_system: Some(true),
            ..BuildProviderRequestMessagesInput::default()
        });
        assert_eq!(
            serde_json::to_value(&mcs.messages).expect("json"),
            json!([user("q1"), assistant_call(), tool(), user("q2"), reminder("plan body"), reminder("hook body"), {"role":"assistant","content":"a2"}, steer()])
        );
        assert_eq!(
            sources(&mcs),
            [
                Some(0),
                Some(1),
                Some(2),
                Some(4),
                None,
                None,
                Some(6),
                Some(7)
            ]
        );
        let diagnostics = ProviderRequestMessageProjectionDiagnostics {
            bubbled_attachment_entry_count: 1,
            latest_real_user_message_index: Some(7),
            stripped_runtime_meta_count: 5,
            cache_control_index: None,
        };
        assert_eq!(mcs.diagnostics, diagnostics);

        let plain = run(BuildProviderRequestMessagesInput {
            entries: &entries,
            use_mid_conversation_system: Some(false),
            ..BuildProviderRequestMessagesInput::default()
        });
        assert_eq!(
            serde_json::to_value(&plain.messages).expect("json"),
            json!([user("q1"), assistant_call(), tool(), reminder("hook body"), user("q2"), reminder("plan body"), {"role":"assistant","content":"a2"}, steer()])
        );
        assert_eq!(
            sources(&plain),
            [
                Some(0),
                Some(1),
                Some(2),
                None,
                Some(4),
                None,
                Some(6),
                Some(7)
            ]
        );
        assert_eq!(plain.diagnostics, diagnostics);
    }

    #[test]
    fn cache_control_and_tool_search_notices() {
        let entries = entries();
        let loaded = BTreeSet::from(["c1".to_string()]);
        let cached = run(BuildProviderRequestMessagesInput {
            entries: &entries,
            apply_cache_control: Some(true),
            loaded_tool_call_ids: Some(&loaded),
            ..BuildProviderRequestMessagesInput::default()
        });
        let mut last = steer();
        last["cacheControl"] = json!({ "type": "ephemeral" });
        assert_eq!(
            serde_json::to_value(&cached.messages).expect("json"),
            json!([user("q1"), assistant_call(), tool(), user("Tool loaded."), user("q2"), reminder("plan body"), reminder("hook body"), {"role":"assistant","content":"a2"}, last])
        );
        assert_eq!(
            sources(&cached),
            [
                Some(0),
                Some(1),
                Some(2),
                None,
                Some(4),
                None,
                None,
                Some(6),
                Some(7)
            ]
        );
        assert_eq!(
            cached.diagnostics,
            ProviderRequestMessageProjectionDiagnostics {
                bubbled_attachment_entry_count: 1,
                latest_real_user_message_index: Some(8),
                stripped_runtime_meta_count: 5,
                cache_control_index: Some(8),
            }
        );

        let skipped = run(BuildProviderRequestMessagesInput {
            entries: &entries,
            apply_cache_control: Some(true),
            skip_cache_write: Some(true),
            ..BuildProviderRequestMessagesInput::default()
        });
        assert_eq!(
            serde_json::to_value(&skipped.messages).expect("json"),
            json!([user("q1"), assistant_call(), tool(), user("q2"), reminder("plan body"), reminder("hook body"), {"role":"assistant","content":"a2","cacheControl":{"type":"ephemeral"}}, steer()])
        );
        assert_eq!(
            skipped.diagnostics,
            ProviderRequestMessageProjectionDiagnostics {
                bubbled_attachment_entry_count: 1,
                latest_real_user_message_index: Some(7),
                stripped_runtime_meta_count: 5,
                cache_control_index: Some(6),
            }
        );
    }
}
