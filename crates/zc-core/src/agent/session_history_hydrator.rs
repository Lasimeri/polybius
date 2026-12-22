//! Port of `apps/zcode-cli/packages/core/src/agent/session-history-hydrator.ts` (598 lines):
//! session history hydration, the rebuild of the provider-visible context from the stored
//! messages.
//!
//! Mapping: the async function is blocking; `Promise.all` over a completed part's attachments
//! is `zc_rt::par::par_map` (results in input order). The inline `input` and `options` object
//! types are [`HydrateMessageHistoryFromSessionInput`] and [`ActiveSessionMessagesOptions`].
//! The JavaScript spreads that merge runtime metadata are written as field assignments with
//! the same precedence. The persisted ToolSearch content items and the media blocks are model
//! content blocks of the same shape (the original passes them as they are); the conversion
//! goes through their shared JSON form. A tool state's `input` is read from whichever state
//! the part is in.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, SyntheticUserMessageSource, TextPart, ToolPart,
    ToolState,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, ModelMessageRole, ModelReasoningContentBlock,
    ModelTextContentBlock, model_message_content_to_text,
};
use zc_contracts::rewind::index::{
    ActiveConversationBranchOptions, select_active_conversation_branch,
};
use zc_contracts::tools::deferred_tool_call::{ModelCallWrapper, model_call_wrapper_schema};
use zc_rt::par::par_map;

use crate::agent::agent_listing_metadata::parse_agent_listing_delta;
use crate::agent::compact_session::{
    compact_active_session_messages, is_active_compaction_boundary_part,
};
use crate::agent::file_part_hydration::{
    file_part_to_content_block, project_persisted_tool_media_content,
};
use crate::agent::message_history::{
    MessageHistory, MessageModelIdentity, ModelInputMessage, RuntimeAttachmentEntry,
    RuntimeMessageEntry, RuntimeMessageMessageEntry, RuntimeMessageMetadata, RuntimeMessageSource,
    RuntimeOwnMessageSource, ToolCallInput, UserMessageAttachment, build_user_message_entries,
    is_known_system_reminder_source, legacy_synthetic_runtime_metadata, real_user_runtime_metadata,
    system_reminder_attachment_entry, system_reminder_runtime_metadata,
    todo_reminder_runtime_metadata,
};
use crate::agent::message_history_usage::persisted_token_usage_baseline;
use crate::agent::runtime_input_presentation::runtime_input_metadata;
use crate::agent::tool_part_order::select_tool_parts_for_history;
use crate::agent::tool_search_hydration::{
    hydrate_compact_discovery, hydrate_tool_search_announcement, hydrate_tool_search_content,
};
use crate::system_reminder::source::{
    SystemReminderDeliveryChannel, SystemReminderProviderVisibility, SystemReminderSource,
    get_system_reminder_descriptor, wrap_system_reminder_for_source,
};

const INTERRUPTED_TOOL_RESULT: &str = "[Tool execution was interrupted before resume]";

/// `SessionHistoryHydrationResult`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionHistoryHydrationResult {
    /// The messages that added entries to the history.
    pub applied_message_count: usize,
    /// The tool calls that had no result and got the interrupted marker.
    pub interrupted_tool_count: usize,
    /// The active messages.
    pub message_count: usize,
    /// The parts of the active messages after deduplication and filtering.
    pub part_count: usize,
}

/// The `input` of [`hydrate_message_history_from_session`].
pub struct HydrateMessageHistoryFromSessionInput<'a> {
    /// The logger.
    pub logger: Option<&'a Arc<dyn Logger>>,
    /// The artifact store media references are read from.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// The message the active branch is cut after.
    pub branch_cut_after_message_id: Option<MessageId>,
    /// The history the entries are added to.
    pub history: &'a mut dyn MessageHistory,
    /// The stored messages.
    pub messages: &'a [MessageWithParts],
    /// The message a rewind created.
    pub rewind_created_message_id: Option<MessageId>,
    /// The messages a rewind kept.
    pub rewind_kept_message_ids: Option<Vec<MessageId>>,
    /// The message a rewind returned to.
    pub rewind_target_message_id: Option<MessageId>,
}

/// `hydrateMessageHistoryFromSession(input)`.
pub fn hydrate_message_history_from_session(
    input: HydrateMessageHistoryFromSessionInput<'_>,
) -> SessionHistoryHydrationResult {
    let active_messages = active_session_messages(
        input.messages,
        &ActiveSessionMessagesOptions {
            branch_cut_after_message_id: input.branch_cut_after_message_id.clone(),
            include_compact_preserved_segment: None,
            rewind_created_message_id: input.rewind_created_message_id.clone(),
            rewind_kept_message_ids: input.rewind_kept_message_ids.clone(),
            rewind_target_message_id: input.rewind_target_message_id.clone(),
        },
    );
    let mut applied_message_count = 0;
    let mut interrupted_tool_count = 0;
    let mut part_count = 0;

    for message in &active_messages {
        // The old topic background is replaced by a viewable text attachment; the stored record
        // stays, but a restore must not inject it hidden again.
        if let MessageInfo::User(info) = &message.info
            && info.synthetic == Some(true)
            && info.source == Some(SyntheticUserMessageSource::BotTopicContext)
        {
            continue;
        }
        let parts: Vec<MessagePart> = dedupe_parts(&message.parts)
            .into_iter()
            .filter(|part| match part {
                MessagePart::Text(part) => {
                    !(part.synthetic == Some(true)
                        && metadata_from_synthetic_text_part(part).source
                            == RuntimeMessageSource::SystemReminder(
                                SystemReminderSource::BotTopicContext,
                            ))
                }
                _ => true,
            })
            .collect();
        part_count += parts.len();

        if let MessageInfo::User(info) = &message.info {
            let shared_context_status =
                if info.source == Some(SyntheticUserMessageSource::SharedContext) {
                    info.metadata
                        .as_ref()
                        .and_then(|metadata| metadata.get("sharedContextStatus"))
                } else {
                    None
                };
            if info.source == Some(SyntheticUserMessageSource::SharedContext)
                && shared_context_status.is_some_and(|status| status.as_str() != Some("attached"))
            {
                // The pending or reserved context of a share handover is only a local candidate;
                // it must not slip into the provider history before the user's first send. After
                // attach the runtime injects it once, explicitly.
                continue;
            }
            // The session persists the raw synthetic notice; wrapping it as a user
            // <system-reminder> during hydration would lose the attachment source for the later
            // mid-conversation system projection.
            if let Some(synthetic_attachment) =
                synthetic_system_reminder_attachment_from_parts(&parts)
            {
                input
                    .history
                    .add_entries(&[RuntimeMessageEntry::Attachment(synthetic_attachment)]);
                applied_message_count += 1;
                continue;
            }

            let mut entries = user_entries_from_parts(&parts, input.artifact_store);
            if entries.is_empty() {
                continue;
            }
            let presentation = info
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("inputPresentation"))
                .and_then(runtime_input_metadata);
            let boundary_part = parts
                .iter()
                .find(|part| is_active_compaction_boundary_part(part));
            let compact_boundary = match boundary_part {
                Some(MessagePart::Compaction(part)) => part
                    .compact_boundary
                    .as_ref()
                    .and_then(|boundary| serde_json::to_value(boundary).ok())
                    .and_then(|boundary| hydrate_compact_discovery(&boundary)),
                _ => None,
            };
            if let Some(compact_boundary) = compact_boundary
                && let Some(first) = entries.first_mut()
            {
                match first {
                    RuntimeMessageEntry::Message(entry) => {
                        let mut metadata = entry
                            .metadata
                            .clone()
                            .unwrap_or_else(legacy_synthetic_runtime_metadata);
                        metadata.compact_boundary = Some(compact_boundary);
                        entry.metadata = Some(metadata);
                    }
                    RuntimeMessageEntry::Attachment(entry) => {
                        entry.metadata.compact_boundary = Some(compact_boundary);
                    }
                }
            }
            match presentation {
                Some(presentation) => {
                    let entries: Vec<RuntimeMessageEntry> = entries
                        .into_iter()
                        .map(|entry| match entry {
                            RuntimeMessageEntry::Attachment(entry) => {
                                RuntimeMessageEntry::Attachment(entry)
                            }
                            RuntimeMessageEntry::Message(mut entry) => {
                                let metadata = match entry.metadata.take() {
                                    Some(mut metadata) => {
                                        metadata.source = presentation.source;
                                        metadata.input_presentation =
                                            presentation.input_presentation;
                                        metadata
                                    }
                                    None => presentation.clone(),
                                };
                                entry.metadata = Some(metadata);
                                RuntimeMessageEntry::Message(entry)
                            }
                        })
                        .collect();
                    input.history.add_entries(&entries);
                }
                None => input.history.add_entries(&entries),
            }
            applied_message_count += 1;
            continue;
        }

        let MessageInfo::Assistant(info) = &message.info else {
            continue;
        };
        let text = assistant_text_from_parts(&parts);
        let reasoning = assistant_reasoning_from_parts(&parts);
        let tool_part_list: Vec<ToolPart> = parts
            .iter()
            .filter_map(|part| match part {
                MessagePart::Tool(part) => Some(part.clone()),
                _ => None,
            })
            .collect();
        let tool_parts = select_tool_parts_for_history(&tool_part_list);
        // The live history keeps an empty assistant with a valid provider usage as the
        // estimation anchor; the old hydration dropped it unconditionally, so the context
        // estimate differed before and after a restart.
        if js_trim(&text).is_empty()
            && reasoning.is_empty()
            && tool_parts.is_empty()
            && persisted_token_usage_baseline(Some(&info.tokens)).is_none()
        {
            continue;
        }

        let tool_calls: Vec<ToolCallInput> = tool_parts
            .iter()
            .map(|part| ToolCallInput {
                model_call_wrapper: model_call_wrapper_from_part(part),
                id: part.call_id.clone(),
                name: history_tool_name_from_part(part),
                input: tool_state_input(&part.state),
            })
            .collect();
        let model = match (&info.model_id, &info.provider_id) {
            (Some(model_id), Some(provider_id))
                if !model_id.is_empty() && !provider_id.is_empty() =>
            {
                Some(MessageModelIdentity {
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                })
            }
            _ => None,
        };
        input.history.add_assistant(
            &text,
            Some(&tool_calls),
            Some(&reasoning),
            model.as_ref(),
            Some(&info.tokens),
        );
        applied_message_count += 1;

        for part in &tool_parts {
            let tool_name = history_tool_name_from_part(part);
            let model_call_wrapper = model_call_wrapper_from_part(part);
            if let ToolState::Completed(state) = &part.state {
                // A live tool result carries structured media, but the old restore read only the
                // output summary, so the real media of Read or MCP was lost after a model switch
                // or a cold restore.
                let attachment_blocks: Vec<ModelMessageContentBlock> = match &state.attachments {
                    Some(attachments) => par_map(
                        attachments.clone(),
                        attachments.len().max(1),
                        |attachment| file_part_to_content_block(&attachment, input.artifact_store),
                    ),
                    None => Vec::new(),
                };
                // An old completed part may have attachments too; only a complete, valid layout
                // proves they belong to the new provider-visible media content. When it is
                // missing or broken, the legacy output stays.
                let projected_media_content = if attachment_blocks.is_empty() {
                    None
                } else {
                    project_persisted_tool_media_content(
                        state.metadata.get("modelContentLayout"),
                        &attachment_blocks,
                    )
                };
                let content =
                    hydrate_tool_search_content(state.metadata.get("modelContent"), input.logger)
                        .and_then(|items| {
                            serde_json::to_value(items).ok().and_then(|items| {
                                serde_json::from_value::<Vec<ModelMessageContentBlock>>(items).ok()
                            })
                        })
                        .or(projected_media_content)
                        .map(ModelMessageContent::Blocks)
                        .unwrap_or_else(|| ModelMessageContent::Text(state.output.clone()));
                input.history.add_tool_result(
                    &part.call_id,
                    &tool_name,
                    content,
                    true,
                    Some(false),
                    model_call_wrapper,
                );
                continue;
            }

            if let ToolState::Error(state) = &part.state {
                let persisted_model_content = state
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.get("modelContent"));
                // The live path uses ToolExecutionResult.modelContent, but the old restore replayed
                // state.error, which is meant for the UI and logs; the persisted string wins, and old
                // sessions stay compatible.
                let content = match persisted_model_content.and_then(Value::as_str) {
                    Some(model_content) => model_content.to_string(),
                    None => state.error.clone(),
                };
                input.history.add_tool_result(
                    &part.call_id,
                    &tool_name,
                    ModelMessageContent::Text(content),
                    false,
                    Some(true),
                    model_call_wrapper,
                );
                continue;
            }

            interrupted_tool_count += 1;
            input.history.add_tool_result(
                &part.call_id,
                &tool_name,
                ModelMessageContent::Text(INTERRUPTED_TOOL_RESULT.to_string()),
                false,
                Some(true),
                model_call_wrapper,
            );
        }
    }

    SessionHistoryHydrationResult {
        applied_message_count,
        interrupted_tool_count,
        message_count: active_messages.len(),
        part_count,
    }
}

/// The `options` of [`active_session_messages`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveSessionMessagesOptions {
    /// The message the active branch is cut after.
    pub branch_cut_after_message_id: Option<MessageId>,
    /// Whether the preserved segment of the last compaction is put back (default `true`).
    pub include_compact_preserved_segment: Option<bool>,
    /// The message a rewind created.
    pub rewind_created_message_id: Option<MessageId>,
    /// The messages a rewind kept.
    pub rewind_kept_message_ids: Option<Vec<MessageId>>,
    /// The message a rewind returned to.
    pub rewind_target_message_id: Option<MessageId>,
}

impl ActiveSessionMessagesOptions {
    fn branch_options(&self) -> ActiveConversationBranchOptions {
        ActiveConversationBranchOptions {
            branch_cut_after_message_id: self.branch_cut_after_message_id.clone(),
            rewind_created_message_id: self.rewind_created_message_id.clone(),
            rewind_kept_message_ids: self.rewind_kept_message_ids.clone(),
            rewind_target_message_id: self.rewind_target_message_id.clone(),
        }
    }
}

/// `activeSessionMessages(messages, options = {})`.
pub fn active_session_messages(
    messages: &[MessageWithParts],
    options: &ActiveSessionMessagesOptions,
) -> Vec<MessageWithParts> {
    fn message_id(message: &MessageWithParts) -> &str {
        message.info.id().as_str()
    }
    if options
        .branch_cut_after_message_id
        .as_deref()
        .is_none_or(str::is_empty)
    {
        // Old data has no branch cut and keeps the compact-first / createdMessageID semantics;
        // historically invalid kept ids before a compaction must not be read as a new-style
        // branch, or an existing cold restore would change.
        let legacy_compact_index = messages
            .iter()
            .rposition(|message| message.parts.iter().any(is_active_compaction_boundary_part));
        let compact_active_messages = match legacy_compact_index {
            Some(index) => compact_active_session_messages(
                messages,
                index,
                options.include_compact_preserved_segment != Some(false),
            ),
            None => messages.to_vec(),
        };
        if let (Some(kept_ids), Some(index)) =
            (&options.rewind_kept_message_ids, legacy_compact_index)
        {
            let post_compact_ids: Vec<&str> = messages[index..]
                .iter()
                .map(|message| message.info.id().as_str())
                .collect();
            if !kept_ids
                .iter()
                .any(|message_id| post_compact_ids.contains(&message_id.as_str()))
            {
                return compact_active_messages;
            }
        }
        return select_active_conversation_branch(
            &compact_active_messages,
            &message_id,
            &options.branch_options(),
        );
    }

    // The last compaction boundary. The opposite order would make the kept prefix before a
    // compaction unrecoverable.
    let branch_active_messages =
        select_active_conversation_branch(messages, &message_id, &options.branch_options());
    let last_compaction_index = branch_active_messages
        .iter()
        .rposition(|message| message.parts.iter().any(is_active_compaction_boundary_part));
    match last_compaction_index {
        Some(index) => compact_active_session_messages(
            &branch_active_messages,
            index,
            options.include_compact_preserved_segment != Some(false),
        ),
        None => branch_active_messages,
    }
}

/// `dedupeParts(parts)`: a JavaScript `Map` by part id: the first position of an id, the last
/// part stored under it.
fn dedupe_parts(parts: &[MessagePart]) -> Vec<MessagePart> {
    let mut order: Vec<&str> = Vec::new();
    let mut by_id: HashMap<&str, &MessagePart> = HashMap::new();
    for part in parts {
        let id = part_id(part);
        if by_id.insert(id, part).is_none() {
            order.push(id);
        }
    }
    order
        .into_iter()
        .filter_map(|id| by_id.get(id).map(|part| (*part).clone()))
        .collect()
}

/// `userEntriesFromParts(parts, artifactStore)`.
fn user_entries_from_parts(
    parts: &[MessagePart],
    artifact_store: Option<&dyn ToolArtifactStorePort>,
) -> Vec<RuntimeMessageEntry> {
    let mut attachments: Vec<UserMessageAttachment> = Vec::new();
    let mut prompt_blocks: Vec<ModelMessageContentBlock> = Vec::new();
    let mut synthetic_attachment_entries: Vec<RuntimeMessageEntry> = Vec::new();

    for part in parts {
        match part {
            MessagePart::Text(part) if part.ignored != Some(true) => {
                if let Some(synthetic_attachment) =
                    synthetic_system_reminder_attachment_from_text_part(part)
                {
                    synthetic_attachment_entries
                        .push(RuntimeMessageEntry::Attachment(synthetic_attachment));
                    continue;
                }
                prompt_blocks.push(ModelMessageContentBlock::Text(text_content_block(
                    text_part_to_provider_text(part),
                )));
            }
            MessagePart::File(part) => {
                attachments.push(UserMessageAttachment {
                    filename: part.filename.clone(),
                    mime: part.mime.clone(),
                    source: part.source.clone(),
                    metadata: part.metadata.clone(),
                    content_block: file_part_to_content_block(part, artifact_store),
                });
            }
            MessagePart::Agent(part) => {
                prompt_blocks.push(ModelMessageContentBlock::Text(text_content_block(format!(
                    "[Selected agent: {}]",
                    part.name
                ))));
            }
            _ => {}
        }
    }

    let prompt = if attachments.is_empty() {
        ModelMessageContent::Text(
            prompt_blocks
                .iter()
                .map(|block| match block {
                    ModelMessageContentBlock::Text(block) => block.text.as_str(),
                    _ => "",
                })
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"),
        )
    } else {
        ModelMessageContent::Blocks(prompt_blocks)
    };
    let (user_entry, prompt_attachment_entries) = build_user_message_entries(&prompt, &attachments);
    let content = user_entry.message.content;
    let has_user_content = !js_trim(&model_message_content_to_text(&content)).is_empty();
    let user_metadata = metadata_from_user_parts(parts);
    // After a text attachment is restored from its raw file part as a prompt_attachment, a
    // real_user envelope with an empty body was dropped as empty by trim, so the provider
    // history of a live session and of a resumed one differed. Only the agent's memory anchor
    // is restored here; a bare empty user and a purely synthetic or meta user still make no
    // empty message.
    let should_restore_real_user_envelope = has_user_content
        || (user_metadata.source
            == RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::RealUser)
            && !prompt_attachment_entries.is_empty());
    if !should_restore_real_user_envelope
        && synthetic_attachment_entries.is_empty()
        && prompt_attachment_entries.is_empty()
    {
        return Vec::new();
    }
    let mut entries: Vec<RuntimeMessageEntry> = Vec::new();
    if should_restore_real_user_envelope {
        entries.push(RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
            kind: None,
            message: ModelInputMessage {
                role: ModelMessageRole::User,
                content,
                cache_control: None,
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
                model_call_wrapper: None,
                is_error: None,
                provider_id: None,
                model_id: None,
            },
            metadata: Some(user_metadata),
            tokens: None,
            query_scope: None,
        }));
    }
    entries.extend(synthetic_attachment_entries);
    entries.extend(
        prompt_attachment_entries
            .into_iter()
            .map(RuntimeMessageEntry::Attachment),
    );
    entries
}

/// `textPartToProviderText(part)`.
fn text_part_to_provider_text(part: &TextPart) -> String {
    if part.synthetic != Some(true) {
        return part.text.clone();
    }
    if is_provider_wrapped_system_reminder_text(&part.text) {
        return part.text.clone();
    }

    let runtime_metadata = runtime_message_metadata_from_part_metadata(part.metadata.as_ref());
    let part_source = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("source"))
        .and_then(Value::as_str);
    let runtime_source = runtime_metadata.as_ref().map(|metadata| metadata.source);
    if runtime_source
        == Some(RuntimeMessageSource::SystemReminder(
            SystemReminderSource::TaskStatus,
        ))
        && part_source != Some("background_task")
    {
        return wrap_system_reminder_for_source(SystemReminderSource::TaskStatus, &part.text)
            .unwrap_or_else(|_| part.text.clone());
    }
    if runtime_source
        == Some(RuntimeMessageSource::SystemReminder(
            SystemReminderSource::QueuedSystemNotification,
        ))
        || part_source == Some("subagent")
    {
        // A subagent notification is likewise wrapped only when the provider history is
        // restored, so the raw transcript of the session and the UI stays unchanged.
        return wrap_system_reminder_for_source(
            SystemReminderSource::QueuedSystemNotification,
            &part.text,
        )
        .unwrap_or_else(|_| part.text.clone());
    }
    part.text.clone()
}

/// `syntheticSystemReminderAttachmentFromParts(parts)`.
fn synthetic_system_reminder_attachment_from_parts(
    parts: &[MessagePart],
) -> Option<RuntimeAttachmentEntry> {
    let visible_parts: Vec<&MessagePart> = parts
        .iter()
        .filter(|part| !matches!(part, MessagePart::Text(part) if part.ignored == Some(true)))
        .collect();
    if visible_parts.len() != 1 {
        return None;
    }
    let MessagePart::Text(part) = visible_parts[0] else {
        return None;
    };
    if part.synthetic != Some(true) {
        return None;
    }
    synthetic_system_reminder_attachment_from_text_part(part)
}

/// `syntheticSystemReminderAttachmentFromTextPart(part)`.
fn synthetic_system_reminder_attachment_from_text_part(
    part: &TextPart,
) -> Option<RuntimeAttachmentEntry> {
    if part.synthetic != Some(true) {
        return None;
    }
    if js_trim(&part.text).is_empty() {
        return None;
    }
    let metadata = metadata_from_synthetic_text_part(part);
    // An old wrapping is adapted only by a validated announcement identity; the reminder
    // source is never inferred from an ordinary user text.
    let announcement = metadata.tool_search_announcement.is_some();
    let wrapped = is_provider_wrapped_system_reminder_text(&part.text);
    if wrapped && !announcement {
        return None;
    }
    let source = is_restorable_system_reminder_attachment_source(metadata.source)?;

    let content = if wrapped && announcement {
        strip_system_reminder_wrapper(js_trim(&part.text))
    } else {
        part.text.clone()
    };
    Some(RuntimeAttachmentEntry {
        metadata,
        ..system_reminder_attachment_entry(source, content)
    })
}

/// `.replace(/^<system-reminder>\s*/, "").replace(/\s*<\/system-reminder>$/, "")` on the
/// trimmed text.
fn strip_system_reminder_wrapper(text: &str) -> String {
    const OPEN: &str = "<system-reminder>";
    const CLOSE: &str = "</system-reminder>";
    let text = match text.strip_prefix(OPEN) {
        Some(rest) => rest.trim_start_matches(zc_json::number::is_js_whitespace),
        None => text,
    };
    match text.strip_suffix(CLOSE) {
        Some(rest) => rest
            .trim_end_matches(zc_json::number::is_js_whitespace)
            .to_string(),
        None => text.to_string(),
    }
}

/// `isRestorableSystemReminderAttachmentSource(source)`: the reminder source, when it is one
/// a restore may rebuild as an attachment.
fn is_restorable_system_reminder_attachment_source(
    source: RuntimeMessageSource,
) -> Option<SystemReminderSource> {
    let RuntimeMessageSource::SystemReminder(source) = source else {
        return None;
    };
    let descriptor = get_system_reminder_descriptor(source);
    (descriptor.is_meta
        && descriptor.provider_visibility == SystemReminderProviderVisibility::ProviderVisible
        && descriptor.channel != SystemReminderDeliveryChannel::RealUser
        && descriptor.channel != SystemReminderDeliveryChannel::ToolResult)
        .then_some(source)
}

/// `isProviderWrappedSystemReminderText(text)`.
fn is_provider_wrapped_system_reminder_text(text: &str) -> bool {
    text.trim_start_matches(zc_json::number::is_js_whitespace)
        .starts_with("<system-reminder")
}

/// `metadataFromUserParts(parts)`.
fn metadata_from_user_parts(parts: &[MessagePart]) -> RuntimeMessageMetadata {
    let visible_text_parts: Vec<&TextPart> = parts
        .iter()
        .filter_map(|part| match part {
            MessagePart::Text(part) if part.ignored != Some(true) => Some(part),
            _ => None,
        })
        .collect();
    let has_real_user_text = visible_text_parts
        .iter()
        .any(|part| part.synthetic != Some(true));
    let has_structured_user_part = parts
        .iter()
        .any(|part| matches!(part, MessagePart::File(_) | MessagePart::Agent(_)));
    if has_real_user_text || has_structured_user_part {
        return real_user_runtime_metadata();
    }

    let Some(synthetic_text_part) = visible_text_parts
        .into_iter()
        .find(|part| part.synthetic == Some(true))
    else {
        return real_user_runtime_metadata();
    };

    metadata_from_synthetic_text_part(synthetic_text_part)
}

/// `metadataFromSyntheticTextPart(part)`.
fn metadata_from_synthetic_text_part(part: &TextPart) -> RuntimeMessageMetadata {
    let source = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("source"));
    let source_text = source.and_then(Value::as_str);
    if source_text == Some("background_task") || source_text == Some("subagent_message") {
        // The runtime command carrier matches a direct user-like injection; even when old
        // persistence carried system reminder metadata, a restore must not wrap a background
        // completion or a child's reply as a reminder again.
        return legacy_synthetic_runtime_metadata();
    }

    if let Some(persisted_runtime_metadata) =
        runtime_message_metadata_from_part_metadata(part.metadata.as_ref())
    {
        return persisted_runtime_metadata;
    }

    match source_text {
        Some("subagent") => {
            return system_reminder_runtime_metadata(
                SystemReminderSource::QueuedSystemNotification,
            );
        }
        Some("todo_reminder") => return todo_reminder_runtime_metadata(),
        Some("goal-continuation") => {
            return system_reminder_runtime_metadata(SystemReminderSource::TargetContinuation);
        }
        Some("rewind") | Some("fork") => {
            return system_reminder_runtime_metadata(SystemReminderSource::RewindNotice);
        }
        _ => {}
    }
    if let Some(source) = source.and_then(is_known_system_reminder_source) {
        return system_reminder_runtime_metadata(source);
    }

    legacy_synthetic_runtime_metadata()
}

/// `runtimeMessageMetadataFromPartMetadata(metadata)`.
fn runtime_message_metadata_from_part_metadata(
    metadata: Option<&Map<String, Value>>,
) -> Option<RuntimeMessageMetadata> {
    let runtime_message = metadata?.get("runtimeMessage")?.as_object()?;

    if let Some(presentation) = runtime_message
        .get("inputPresentation")
        .and_then(runtime_input_metadata)
    {
        return Some(presentation);
    }
    let source = runtime_message.get("source");
    match source.and_then(Value::as_str) {
        Some("agent_listing_delta") => {
            let delta = runtime_message
                .get("agentListingDelta")
                .and_then(parse_agent_listing_delta);
            let mut metadata =
                system_reminder_runtime_metadata(SystemReminderSource::AgentListingDelta);
            metadata.agent_listing_delta = delta;
            return Some(metadata);
        }
        Some("real_user") => return Some(real_user_runtime_metadata()),
        Some("legacy_synthetic") | Some("tool_search_announcement") => {
            let announcement =
                hydrate_tool_search_announcement(runtime_message.get("toolSearchAnnouncement"));
            let mut metadata = legacy_synthetic_runtime_metadata();
            if let Some(announcement) = announcement {
                metadata.source = RuntimeMessageSource::SystemReminder(
                    SystemReminderSource::ToolSearchAnnouncement,
                );
                metadata.tool_search_announcement = Some(announcement);
            }
            return Some(metadata);
        }
        Some("todo_reminder") => return Some(todo_reminder_runtime_metadata()),
        _ => {}
    }
    if let Some(source) = source.and_then(is_known_system_reminder_source) {
        return Some(system_reminder_runtime_metadata(source));
    }

    None
}

/// `assistantTextFromParts(parts)`.
fn assistant_text_from_parts(parts: &[MessagePart]) -> String {
    let mut chunks: Vec<&str> = Vec::new();

    for part in parts {
        if let MessagePart::Text(part) = part
            && part.ignored != Some(true)
        {
            chunks.push(&part.text);
        }
    }

    chunks.join("\n\n")
}

/// `assistantReasoningFromParts(parts)`.
fn assistant_reasoning_from_parts(parts: &[MessagePart]) -> Vec<ModelReasoningContentBlock> {
    let mut blocks: Vec<ModelReasoningContentBlock> = Vec::new();

    for part in parts {
        if let MessagePart::Reasoning(part) = part {
            blocks.push(reasoning_content_block(
                part.text.clone(),
                part.metadata.clone(),
            ));
        }
    }

    blocks
}

/// `modelCallWrapperFromPart(part)`.
fn model_call_wrapper_from_part(part: &ToolPart) -> Option<ModelCallWrapper> {
    let value = part.metadata.as_ref()?.get("modelCallWrapper")?;
    let parsed = zc_schema::zod3::parse(&model_call_wrapper_schema(), value).ok()?;
    zc_schema::typed::from_value(parsed).ok()
}

/// `historyToolNameFromPart(part)`.
fn history_tool_name_from_part(part: &ToolPart) -> String {
    // An empty name could only rely on the non-empty ToolPart.tool in a cold hydration; the
    // value is restored by the field's presence, never by a truthy test that would overwrite
    // an empty name with the placeholder again.
    match part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("providerToolName"))
        .and_then(Value::as_str)
    {
        Some(provider_tool_name) => provider_tool_name.to_string(),
        None => part.tool.clone(),
    }
}

/// `part.state.input` of whichever state the part is in.
fn tool_state_input(state: &ToolState) -> Value {
    let input = match state {
        ToolState::Pending(state) => &state.input,
        ToolState::Running(state) => &state.input,
        ToolState::Completed(state) => &state.input,
        ToolState::Error(state) => &state.input,
    };
    Value::Object(input.clone())
}

/// `part.id` (every part variant has one; the contracts' `MessagePart::ids`).
fn part_id(part: &MessagePart) -> &str {
    part.ids().0
}

/// `text.trim()` with the JavaScript whitespace set.
fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `{ type: "text", text }`.
fn text_content_block(text: impl Into<String>) -> ModelTextContentBlock {
    ModelTextContentBlock { text: text.into() }
}

/// `{ type: "reasoning", text, providerOptions: metadata ? { ...metadata } : undefined }`.
fn reasoning_content_block(
    text: String,
    provider_options: Option<Map<String, Value>>,
) -> ModelReasoningContentBlock {
    ModelReasoningContentBlock {
        text,
        provider_options,
    }
}
