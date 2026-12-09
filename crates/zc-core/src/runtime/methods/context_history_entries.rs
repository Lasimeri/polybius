//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/context-history-entries.ts` (16
//! lines): the message history entries of a built context (its system messages, then its meta
//! user attachments as system reminder attachments).
//!
//! Mapping: the context's attachment source (`skills_listing` / `context_prefix`, the
//! `ContextMetaUserAttachmentSource` of context/types.rs) is the same literal as the system
//! reminder source the original passes on.

use crate::agent::message_history::{
    RuntimeMessageEntry, RuntimeMessageMessageEntry, system_reminder_attachment_entry,
};
use crate::context::types::{ContextBuildResult, ContextMetaUserAttachmentSource};
use crate::system_reminder::source::SystemReminderSource;

/// `buildContextHistoryEntries(contextResult)`.
pub fn build_context_history_entries(
    context_result: &ContextBuildResult,
) -> Vec<RuntimeMessageEntry> {
    let mut entries: Vec<RuntimeMessageEntry> = context_result
        .system_messages
        .iter()
        .map(|message| {
            RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
                kind: None,
                message: message.into(),
                metadata: None,
                tokens: None,
                query_scope: None,
            })
        })
        .collect();
    entries.extend(
        context_result
            .meta_user_attachments
            .iter()
            .map(|attachment| {
                RuntimeMessageEntry::Attachment(system_reminder_attachment_entry(
                    match attachment.source {
                        ContextMetaUserAttachmentSource::SkillsListing => {
                            SystemReminderSource::SkillsListing
                        }
                        ContextMetaUserAttachmentSource::ContextPrefix => {
                            SystemReminderSource::ContextPrefix
                        }
                    },
                    attachment.content.clone(),
                ))
            }),
    );
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_json::value::json;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `history entries`): the entries of a built
    /// context with two system messages and both attachment sources.
    #[test]
    fn the_context_entries_are_the_originals() {
        let context_result: ContextBuildResult = serde_json::from_value(json!({
            "sections": [],
            "totalChars": 0,
            "totalTokens": 0,
            "systemMessages": [
                { "role": "system", "content": "first" },
                { "role": "system", "content": "second" }
            ],
            "metaUserAttachments": [
                { "source": "context_prefix", "content": "prefix body" },
                { "source": "skills_listing", "content": "skills body" }
            ]
        }))
        .expect("the context result fixture parses");
        let entries = build_context_history_entries(&context_result);
        assert_eq!(
            serde_json::to_string(&entries).expect("entries serialize"),
            CONTEXT_ENTRIES
        );
    }

    const CONTEXT_ENTRIES: &str = r#"[{"message":{"role":"system","content":"first"}},{"message":{"role":"system","content":"second"}},{"kind":"attachment","content":"prefix body","metadata":{"source":"context_prefix"}},{"kind":"attachment","content":"skills body","metadata":{"source":"skills_listing"}}]"#;
}
