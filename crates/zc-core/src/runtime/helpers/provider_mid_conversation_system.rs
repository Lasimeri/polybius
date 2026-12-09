//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/provider-mid-conversation-system.ts`:
//! mid-conversation system reminders become `system` messages where the provider order allows
//! them, and user reminders elsewhere.
//!
//! Differences that the types force: `ProjectedRuntimeMessageEntry` (in the original a
//! `RuntimeMessageEntry` or the same object with `midSystemProjection`) is one struct with the
//! entry, its identity key (see `provider_entry_origins`) and an optional
//! `mid_system_projection`. A thrown reminder wrapping error is a `RuntimeError`.

use zc_contracts::model::{ModelMessageContent, ModelMessageRole, model_message_content_to_text};

use super::provider_entry_origins::{EntryKey, ProviderEntryOrigins, is_presented_input};
use crate::agent::message_history::{
    ModelInputMessage, RuntimeMessageEntry, RuntimeMessageMessageEntry, RuntimeMessageMetadata,
    RuntimeMessageSource, RuntimeOwnMessageSource, is_known_system_reminder_source,
};
use crate::runtime::types::RuntimeError;
use crate::system_reminder::source::{
    SystemReminderSource, is_mid_conversation_system_source, sanitize_system_reminder_body,
    wrap_system_reminder,
};

/// `PendingMidSystemEntry`.
struct PendingMidSystemEntry {
    entry: ProjectedRuntimeMessageEntry,
    text: String,
}

/// `MidSystemProjection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidSystemProjection {
    /// `fallbackBody`.
    pub fallback_body: String,
}

/// `ProjectedRuntimeMessageEntry`: an entry of the provider projection.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedRuntimeMessageEntry {
    /// The identity of the entry within its projection.
    pub key: EntryKey,
    /// The entry.
    pub entry: RuntimeMessageEntry,
    /// `midSystemProjection`: set on a projected mid-conversation system message entry.
    pub mid_system_projection: Option<MidSystemProjection>,
}

/// `MidSystemProjectionResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct MidSystemProjectionResult {
    /// `entries`.
    pub entries: Vec<ProjectedRuntimeMessageEntry>,
}

/// The reminder source of a runtime message source, if it is a known one
/// (`isKnownSystemReminderSource(source)`).
pub(crate) fn known_system_reminder_source(
    source: &RuntimeMessageSource,
) -> Option<SystemReminderSource> {
    is_known_system_reminder_source(&serde_json::to_value(source).ok()?)
}

/// A user, assistant, system or tool message without the optional fields.
pub(crate) fn plain_message(role: ModelMessageRole, content: String) -> ModelInputMessage {
    ModelInputMessage {
        role,
        content: ModelMessageContent::Text(content),
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        model_call_wrapper: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

/// A message entry without metadata.
fn message_entry(
    message: ModelInputMessage,
    metadata: Option<RuntimeMessageMetadata>,
) -> RuntimeMessageEntry {
    RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
        kind: None,
        message,
        metadata,
        tokens: None,
        query_scope: None,
    })
}

/// `projectMidConversationSystemEntries`.
pub fn project_mid_conversation_system_entries(
    entries: Vec<ProjectedRuntimeMessageEntry>,
    origins: &mut ProviderEntryOrigins,
) -> Result<MidSystemProjectionResult, RuntimeError> {
    let mut projected: Vec<ProjectedRuntimeMessageEntry> = Vec::new();
    let mut pending: Vec<PendingMidSystemEntry> = Vec::new();

    for entry in entries {
        // A mid-turn input is a causal boundary: an ordinary reminder cannot pass it, and it
        // cannot pass a later user message.
        let has_incoming = pending
            .iter()
            .any(|item| is_presented_input(&item.entry.entry));
        let next_is_user = matches!(
            &entry.entry,
            RuntimeMessageEntry::Message(message) if message.message.role == ModelMessageRole::User
        );
        if !pending.is_empty()
            && (is_presented_input(&entry.entry) || (has_incoming && next_is_user))
        {
            flush_pending(&mut projected, &mut pending, origins);
        }
        if let Some(projected_text) = mid_conversation_system_text(&entry.entry) {
            pending.push(PendingMidSystemEntry {
                entry,
                text: projected_text,
            });
            continue;
        }

        if !pending.is_empty() && should_flush_mid_conversation_system_before(&entry.entry) {
            flush_pending(&mut projected, &mut pending, origins);
        }

        projected.push(entry);
    }

    flush_pending(&mut projected, &mut pending, origins);

    Ok(MidSystemProjectionResult {
        entries: validate_mid_conversation_system_positions(projected, origins)?,
    })
}

/// `flushPending`.
fn flush_pending(
    projected: &mut Vec<ProjectedRuntimeMessageEntry>,
    pending: &mut Vec<PendingMidSystemEntry>,
    origins: &mut ProviderEntryOrigins,
) {
    if pending.is_empty() {
        return;
    }
    let pending_items: Vec<PendingMidSystemEntry> = std::mem::take(pending);
    let body = pending_items
        .iter()
        .map(|item| item.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    if let Some(previous) = projected.last_mut()
        && is_projected_mid_system_entry(Some(previous))
    {
        let mut inputs: Vec<&ProjectedRuntimeMessageEntry> = vec![previous];
        inputs.extend(pending_items.iter().map(|item| &item.entry));
        origins.set(previous.key, &inputs);
        if let RuntimeMessageEntry::Message(entry) = &mut previous.entry {
            let content = model_message_content_to_text(&entry.message.content);
            entry.message.content = ModelMessageContent::Text(format!("{content}\n\n{body}"));
        }
        if let Some(projection) = &mut previous.mid_system_projection {
            projection.fallback_body = format!("{}\n\n{body}", projection.fallback_body);
        }
        return;
    }

    if let Some(previous) = projected.last()
        && can_anchor_mid_conversation_system_after(previous)
    {
        let system_entry = ProjectedRuntimeMessageEntry {
            key: origins.key(),
            entry: message_entry(plain_message(ModelMessageRole::System, body.clone()), None),
            mid_system_projection: Some(MidSystemProjection {
                fallback_body: body,
            }),
        };
        let inputs: Vec<&ProjectedRuntimeMessageEntry> =
            pending_items.iter().map(|item| &item.entry).collect();
        origins.set(system_entry.key, &inputs);
        projected.push(system_entry);
        return;
    }

    projected.extend(pending_items.into_iter().map(|item| item.entry));
}

/// `midConversationSystemText`.
fn mid_conversation_system_text(entry: &RuntimeMessageEntry) -> Option<String> {
    let RuntimeMessageEntry::Attachment(entry) = entry else {
        return None;
    };
    let source = known_system_reminder_source(&entry.metadata.source)?;
    if !is_mid_conversation_system_source(source) {
        return None;
    }
    Some(entry.content.clone())
}

/// `shouldFlushMidConversationSystemBefore`: a pending system reminder lands only at an
/// assistant or system boundary, so that it is not put between the tool results of one group
/// (an order the provider refuses).
fn should_flush_mid_conversation_system_before(entry: &RuntimeMessageEntry) -> bool {
    let RuntimeMessageEntry::Message(entry) = entry else {
        return false;
    };
    entry.message.role == ModelMessageRole::Assistant
        || entry.message.role == ModelMessageRole::System
}

/// `canAnchorMidConversationSystemAfter`: the legal anchors follow the provider-visible role; a
/// model-only user message (a goal continuation) is still a user message and is not demoted by
/// its internal source metadata.
fn can_anchor_mid_conversation_system_after(entry: &ProjectedRuntimeMessageEntry) -> bool {
    let RuntimeMessageEntry::Message(entry) = &entry.entry else {
        return false;
    };
    if entry.message.role == ModelMessageRole::Tool {
        return true;
    }
    entry.message.role == ModelMessageRole::User
}

/// `validateMidConversationSystemPositions`: a mid-conversation system message stays only at a
/// legal provider boundary; elsewhere it becomes the old user system reminder, so that the
/// request body has no illegal role order.
fn validate_mid_conversation_system_positions(
    entries: Vec<ProjectedRuntimeMessageEntry>,
    origins: &mut ProviderEntryOrigins,
) -> Result<Vec<ProjectedRuntimeMessageEntry>, RuntimeError> {
    let mut projected: Vec<ProjectedRuntimeMessageEntry> = Vec::new();

    for index in 0..entries.len() {
        let entry = &entries[index];
        let Some(mid_system_projection) = &entry.mid_system_projection else {
            projected.push(entry.clone());
            continue;
        };

        let next = entries.get(index + 1);
        if let Some(previous) = projected.last()
            && can_keep_mid_conversation_system_between(previous, next)
        {
            projected.push(entry.clone());
            continue;
        }

        // The MCS body did not go through the user wrapping; the demotion escapes it itself
        // and cannot assume that the producer did.
        let content = wrap_system_reminder(&sanitize_system_reminder_body(
            &mid_system_projection.fallback_body,
        ))
        .map_err(RuntimeError::new)?;
        let fallback = ProjectedRuntimeMessageEntry {
            key: origins.key(),
            entry: message_entry(
                plain_message(ModelMessageRole::User, content),
                Some(RuntimeMessageMetadata {
                    compact_boundary: None,
                    tool_search_announcement: None,
                    source: RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::LegacySynthetic),
                    agent_listing_delta: None,
                    input_presentation: None,
                }),
            ),
            mid_system_projection: None,
        };
        origins.set(fallback.key, &[entry]);
        projected.push(fallback);
    }

    Ok(projected)
}

/// `canKeepMidConversationSystemBetween`.
fn can_keep_mid_conversation_system_between(
    previous: &ProjectedRuntimeMessageEntry,
    next: Option<&ProjectedRuntimeMessageEntry>,
) -> bool {
    if !can_anchor_mid_conversation_system_after(previous) {
        return false;
    }
    let Some(next) = next else {
        return true;
    };
    if is_projected_mid_system_entry(Some(next)) {
        return true;
    }
    match &next.entry {
        RuntimeMessageEntry::Attachment(_) => false,
        RuntimeMessageEntry::Message(entry) => entry.message.role == ModelMessageRole::Assistant,
    }
}

/// `isProjectedMidSystemEntry`.
fn is_projected_mid_system_entry(entry: Option<&ProjectedRuntimeMessageEntry>) -> bool {
    entry.is_some_and(|entry| entry.mid_system_projection.is_some())
}

/// `moveLegacySystemRemindersAfterToolResultRun`: a legacy or fallback system reminder is plain
/// user text; between the tool results of one group, the Anthropic serialization would only
/// merge roles and would not move the tool results back before the text.
pub fn move_legacy_system_reminders_after_tool_result_run(
    entries: Vec<ProjectedRuntimeMessageEntry>,
) -> Vec<ProjectedRuntimeMessageEntry> {
    let mut projected: Vec<ProjectedRuntimeMessageEntry> = Vec::new();
    let mut pending_legacy_reminders: Vec<ProjectedRuntimeMessageEntry> = Vec::new();

    for entry in entries {
        if is_legacy_system_reminder_entry(&entry)
            && (!pending_legacy_reminders.is_empty() || is_tool_result_entry(projected.last()))
        {
            pending_legacy_reminders.push(entry);
            continue;
        }

        if !pending_legacy_reminders.is_empty() {
            if is_tool_result_entry(Some(&entry)) {
                projected.push(entry);
                continue;
            }
            projected.append(&mut pending_legacy_reminders);
        }

        projected.push(entry);
    }

    projected.append(&mut pending_legacy_reminders);
    projected
}

/// `isLegacySystemReminderEntry`.
fn is_legacy_system_reminder_entry(entry: &ProjectedRuntimeMessageEntry) -> bool {
    match &entry.entry {
        RuntimeMessageEntry::Attachment(_) => true,
        RuntimeMessageEntry::Message(entry) => {
            entry.message.role == ModelMessageRole::User
                && entry.metadata.as_ref().is_some_and(|metadata| {
                    metadata.source
                        == RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::LegacySynthetic)
                })
        }
    }
}

/// `isToolResultEntry`.
fn is_tool_result_entry(entry: Option<&ProjectedRuntimeMessageEntry>) -> bool {
    let Some(RuntimeMessageEntry::Message(entry)) = entry.map(|entry| &entry.entry) else {
        return false;
    };
    entry.message.role == ModelMessageRole::Tool || is_tool_result_user_message(&entry.message)
}

/// `isToolResultUserMessage`.
pub fn is_tool_result_user_message(message: &ModelInputMessage) -> bool {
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
