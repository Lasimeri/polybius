//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/agent-listing.ts`: the runtime's
//! agent listing before a request.
//!
//! `collect_runtime_agent_listing` (top level) is the screen's core over the pieces it reads
//! (the agent definitions, the announced deltas and the embedded search switch); the chat
//! screen (`polybius::chat_agent`) calls it. Over the runtime (eleventh run):
//! `on_runtime::collect_runtime_agent_listing(runtime, entries, tools)` reads the announced
//! deltas from the entries as the original's `collectAgentListingAttachment` does and calls that
//! core, and `append_runtime_agent_listing(runtime, state, tools, trace_context)` persists the
//! listing as a synthetic user notice and only then commits it to the turn's request entries.
//! `tools` is the request's `ModelToolContract` list (the original reads only `name`).

use zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource;
use zc_contracts::model::index::ModelToolContract;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::{Map, json};

use crate::agent::agent_listing_metadata::AgentListingDelta;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::create_message_id;
use crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions;
use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
use crate::runtime::methods::turn_loop_state::TurnRequestState;
use crate::runtime::methods::turn_output_token_continuation::on_runtime::commit_turn_request_entries;
use crate::runtime::types::RuntimeError;
use crate::subagent::definitions::AgentDefinitionsSnapshot;
use crate::subagent::listing::{
    AgentListingAttachment, AgentListingInput, collect_agent_listing_attachment,
};

/// `collectRuntimeAgentListing`: the listing when the request offers the Agent tool and the
/// active types differ from what `announced` already told the model.
pub fn collect_runtime_agent_listing(
    definitions: &AgentDefinitionsSnapshot,
    announced: &[AgentListingDelta],
    tools: &[String],
    embedded_search_enabled: bool,
) -> Option<AgentListingAttachment> {
    if !tools.iter().any(|tool| tool == "Agent") {
        return None;
    }
    collect_agent_listing_attachment(&AgentListingInput {
        definitions,
        announced,
        tools,
        embedded_search_enabled: Some(embedded_search_enabled),
    })
}

/// The original's functions over the runtime.
pub mod on_runtime {
    use crate::agent::message_history::{
        RuntimeAttachmentEntry, RuntimeAttachmentEntryKind, RuntimeMessageEntry,
        RuntimeMessageMetadata, RuntimeMessageSource,
    };
    use crate::runtime::methods::embedded_search_branch::resolve_runtime_embedded_search_enabled;
    use crate::system_reminder::source::SystemReminderSource;

    use super::*;

    /// The announced deltas of `entries`, oldest first: the attachments of source
    /// `agent_listing_delta` that carry a delta.
    fn announced_agent_listing_deltas(entries: &[RuntimeMessageEntry]) -> Vec<AgentListingDelta> {
        entries
            .iter()
            .filter_map(|entry| match entry {
                RuntimeMessageEntry::Attachment(attachment)
                    if attachment.metadata.source
                        == RuntimeMessageSource::SystemReminder(
                            SystemReminderSource::AgentListingDelta,
                        ) =>
                {
                    attachment.metadata.agent_listing_delta.clone()
                }
                _ => None,
            })
            .collect()
    }

    /// `collectRuntimeAgentListing(runtime, entries, tools)`.
    pub fn collect_runtime_agent_listing(
        runtime: &AgentRuntime,
        entries: &[RuntimeMessageEntry],
        tools: &[ModelToolContract],
    ) -> Option<RuntimeAttachmentEntry> {
        let tool_names: Vec<String> = tools.iter().map(|tool| tool.name.clone()).collect();
        collect_runtime_agent_listing_by_names(runtime, entries, &tool_names)
    }

    /// The same over the tools' names: the original's `tools` is `readonly { name: string }[]`
    /// (compaction passes `agentListingTools`, a list of names).
    pub fn collect_runtime_agent_listing_by_names(
        runtime: &AgentRuntime,
        entries: &[RuntimeMessageEntry],
        tool_names: &[String],
    ) -> Option<RuntimeAttachmentEntry> {
        if !tool_names.iter().any(|name| name == "Agent") {
            return None;
        }
        let get_agent_definitions = runtime.lock().get_agent_definitions.clone();
        let definitions = get_agent_definitions();
        let embedded_search_enabled = resolve_runtime_embedded_search_enabled(runtime);
        let announced = announced_agent_listing_deltas(entries);
        let attachment = super::collect_runtime_agent_listing(
            &definitions,
            &announced,
            tool_names,
            embedded_search_enabled,
        )?;
        Some(RuntimeAttachmentEntry {
            kind: RuntimeAttachmentEntryKind::Attachment,
            content: attachment.content,
            cache_control: None,
            metadata: RuntimeMessageMetadata {
                compact_boundary: None,
                tool_search_announcement: None,
                source: RuntimeMessageSource::SystemReminder(
                    SystemReminderSource::AgentListingDelta,
                ),
                agent_listing_delta: Some(attachment.delta),
                input_presentation: None,
            },
        })
    }
}

/// `appendRuntimeAgentListing(runtime, state, tools, traceContext)`: the listing is committed to
/// the authoritative history only after it persisted, so a failure cannot make a later request
/// believe it was announced.
pub fn append_runtime_agent_listing(
    runtime: &AgentRuntime,
    state: &mut TurnRequestState,
    tools: &[ModelToolContract],
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let Some(entry) = on_runtime::collect_runtime_agent_listing(runtime, &state.entries, tools)
    else {
        return Ok(());
    };
    let session_id = runtime.lock().session_id.clone();
    let mut metadata = Map::new();
    metadata.insert("runtimeMessage".to_string(), json!(entry.metadata));
    persist_synthetic_user_notice_for_session(
        runtime,
        PersistSyntheticUserNoticeForSessionOptions {
            message_id: create_message_id(None),
            session_id,
            source: SyntheticUserMessageSource::AgentListingDelta,
            text: entry.content.clone(),
            trace_context: trace_context.clone(),
            metadata: Some(metadata),
            visibility: None,
        },
    )?;
    commit_turn_request_entries(
        runtime,
        state,
        &[crate::agent::message_history::RuntimeMessageEntry::Attachment(entry)],
    );
    Ok(())
}

/// Tests over a constructed runtime, values from `lanes/t5/runtime_tests_probe.ts` (rows
/// `listing.*`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::agent::message_history::RuntimeMessageEntry;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    fn tool(name: &str) -> ModelToolContract {
        serde_json::from_value(json!({ "name": name, "inputSchema": { "type": "object" } }))
            .expect("a tool contract parses")
    }

    #[test]
    fn listing_needs_the_agent_tool_and_is_announced_once() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert!(
            on_runtime::collect_runtime_agent_listing(&runtime, &[], &[tool("Read")]).is_none()
        );
        let first = on_runtime::collect_runtime_agent_listing(&runtime, &[], &[tool("Agent")])
            .expect("the first listing");
        assert!(
            first
                .content
                .starts_with("Available agent types for the Agent tool:\n- Explore: ")
        );
        assert_eq!(
            zc_json::stringify::to_string(&json!(first.metadata.source)),
            r#""agent_listing_delta""#
        );
        let delta = first
            .metadata
            .agent_listing_delta
            .as_ref()
            .expect("the delta");
        assert_eq!(delta.added_types, ["Explore", "general-purpose"]);
        assert!(delta.is_initial);
        assert!(
            on_runtime::collect_runtime_agent_listing(
                &runtime,
                &[RuntimeMessageEntry::Attachment(first)],
                &[tool("Agent")],
            )
            .is_none()
        );
    }
}
