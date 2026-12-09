//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/provider-entry-origins.ts`: which
//! canonical history entries a projected request entry came from.
//!
//! Difference that the types force: the original keys a `WeakMap` by the identity of the entry
//! object. A Rust value has no identity, so every entry of one projection carries an
//! [`EntryKey`] handed out by [`ProviderEntryOrigins::key`]
//! ([`ProjectedRuntimeMessageEntry::key`]); the map is keyed by it. An entry without a recorded
//! origin is its own origin, as in the original.
//! `parseRuntimeInputPresentation(entry.metadata?.inputPresentation)` reads the typed
//! `input_presentation` field, which holds only values the parser accepts.

use std::collections::HashMap;

use zc_contracts::model::{ModelMessageContent, ModelMessageContentBlock, ModelMessageRole};

use super::provider_mid_conversation_system::ProjectedRuntimeMessageEntry;
use crate::agent::message_history::{
    RuntimeAttachmentEntry, RuntimeAttachmentEntryKind, RuntimeMessageEntry,
    RuntimeMessageMetadata, RuntimeMessageQueryScope, RuntimeMessageSource,
    RuntimeOwnMessageSource,
};
use crate::runtime::types::RuntimeError;
use crate::system_reminder::incoming_message::{
    format_incoming_message, is_mid_turn_input_presentation,
};
use crate::system_reminder::source::{SystemReminderSource, wrap_system_reminder_for_source};
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;

/// The identity of one entry of a provider projection (the original's object identity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryKey(u64);

/// `ProviderEntryOrigins`: the projection map owned by one request only; it is written neither
/// into the canonical history nor into the provider payload.
#[derive(Debug, Default)]
pub struct ProviderEntryOrigins {
    origins: HashMap<EntryKey, Vec<RuntimeMessageEntry>>,
    next_key: u64,
}

impl ProviderEntryOrigins {
    /// An empty map.
    pub fn new() -> ProviderEntryOrigins {
        ProviderEntryOrigins::default()
    }

    /// A new identity for an entry of this projection.
    pub fn key(&mut self) -> EntryKey {
        self.next_key += 1;
        EntryKey(self.next_key)
    }

    /// `entry` as a projected entry with a new identity.
    pub fn track(&mut self, entry: RuntimeMessageEntry) -> ProjectedRuntimeMessageEntry {
        ProjectedRuntimeMessageEntry {
            key: self.key(),
            entry,
            mid_system_projection: None,
        }
    }

    /// `get`: the recorded origins, or the entry itself.
    pub fn get(&self, entry: &ProjectedRuntimeMessageEntry) -> Vec<RuntimeMessageEntry> {
        self.origins
            .get(&entry.key)
            .cloned()
            .unwrap_or_else(|| vec![entry.entry.clone()])
    }

    /// `set`: the origins of `entry` are the origins of `inputs`, flattened.
    pub fn set(&mut self, entry: EntryKey, inputs: &[&ProjectedRuntimeMessageEntry]) {
        let origins: Vec<RuntimeMessageEntry> =
            inputs.iter().flat_map(|input| self.get(input)).collect();
        self.origins.insert(entry, origins);
    }

    /// `hasRealUser`.
    pub fn has_real_user(&self, entry: &ProjectedRuntimeMessageEntry) -> bool {
        self.get(entry).iter().any(is_canonical_real_user)
    }

    /// `representative`: the last real user origin, else the last origin that is not an
    /// attachment.
    pub fn representative(
        &self,
        entry: &ProjectedRuntimeMessageEntry,
    ) -> Option<RuntimeMessageEntry> {
        let entries = self.get(entry);
        if let Some(found) = entries
            .iter()
            .rev()
            .find(|item| is_canonical_real_user(item))
        {
            return Some(found.clone());
        }
        entries
            .iter()
            .rev()
            .find(|item| !matches!(item, RuntimeMessageEntry::Attachment(_)))
            .cloned()
    }
}

/// `isCanonicalRealUser`.
fn is_canonical_real_user(entry: &RuntimeMessageEntry) -> bool {
    let RuntimeMessageEntry::Message(entry) = entry else {
        return false;
    };
    entry.query_scope != Some(RuntimeMessageQueryScope::OutputTokenContinuation)
        && entry.message.role == ModelMessageRole::User
        && entry
            .message
            .tool_call_id
            .as_deref()
            .is_none_or(str::is_empty)
        && entry.message.tool_name.as_deref().is_none_or(str::is_empty)
        && entry.metadata.as_ref().is_none_or(|metadata| {
            metadata.source == RuntimeMessageSource::Runtime(RuntimeOwnMessageSource::RealUser)
        })
}

/// The `metadata` of an entry, if it has one.
pub(crate) fn entry_metadata(entry: &RuntimeMessageEntry) -> Option<&RuntimeMessageMetadata> {
    match entry {
        RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
        RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
    }
}

/// `isPresentedInput`.
pub fn is_presented_input(entry: &RuntimeMessageEntry) -> bool {
    entry_metadata(entry).is_some_and(|metadata| metadata.input_presentation.is_some())
}

/// `projectIncomingMessageEntries`: a presented user input becomes its incoming-message text
/// (a mid-turn input becomes an `incoming_message` attachment).
pub fn project_incoming_message_entries(
    entries: &[RuntimeMessageEntry],
    origins: &mut ProviderEntryOrigins,
) -> Result<Vec<ProjectedRuntimeMessageEntry>, RuntimeError> {
    let mut projected_entries = Vec::with_capacity(entries.len());
    for entry in entries {
        let tracked = origins.track(entry.clone());
        let RuntimeMessageEntry::Message(message_entry) = entry else {
            projected_entries.push(tracked);
            continue;
        };
        if message_entry.message.role != ModelMessageRole::User {
            projected_entries.push(tracked);
            continue;
        }
        let Some(presentation) = message_entry
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.input_presentation)
        else {
            projected_entries.push(tracked);
            continue;
        };
        let body = match &message_entry.message.content {
            ModelMessageContent::Text(text) => text.clone(),
            ModelMessageContent::Blocks(blocks) => {
                if blocks
                    .iter()
                    .any(|block| !matches!(block, ModelMessageContentBlock::Text(_)))
                {
                    projected_entries.push(tracked);
                    continue;
                }
                blocks
                    .iter()
                    .map(|block| match block {
                        ModelMessageContentBlock::Text(block) => block.text.as_str(),
                        _ => "",
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };
        let formatted = format_incoming_message(&body, presentation);
        // A new-round notification does not go through the Attachment wrapping; the tags and
        // escaping are added at the same projection boundary, keeping the user identity and
        // the original history.
        let text = if presentation == RuntimeInputPresentation::TaskNotification {
            wrap_system_reminder_for_source(SystemReminderSource::IncomingMessage, &formatted)
                .map_err(RuntimeError::new)?
        } else {
            formatted
        };
        let projected = if is_mid_turn_input_presentation(presentation) {
            RuntimeMessageEntry::Attachment(RuntimeAttachmentEntry {
                kind: RuntimeAttachmentEntryKind::Attachment,
                content: text,
                cache_control: None,
                metadata: RuntimeMessageMetadata {
                    compact_boundary: None,
                    tool_search_announcement: None,
                    source: RuntimeMessageSource::SystemReminder(
                        SystemReminderSource::IncomingMessage,
                    ),
                    agent_listing_delta: None,
                    input_presentation: Some(presentation),
                },
            })
        } else {
            let mut projected = message_entry.clone();
            projected.message.content = ModelMessageContent::Text(text);
            RuntimeMessageEntry::Message(projected)
        };
        let projected = origins.track(projected);
        origins.set(projected.key, &[&tracked]);
        projected_entries.push(projected);
    }
    Ok(projected_entries)
}
