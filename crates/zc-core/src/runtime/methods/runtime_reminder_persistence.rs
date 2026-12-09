//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-reminder-persistence.ts`
//! (120 lines): the hidden reminders that the plain collection and compaction persist; the
//! body and the runtime metadata go into the same text part.
//!
//! Differences from the TypeScript:
//! - `new Set(messageIds)` is an insertion-ordered dedup.
//! - `resolvePersistedReminderModel` returns `{ providerId, modelId }`, which is a
//!   `ModelSelection` without options: the Rust function returns that `ModelSelection`.
//! - `this.sessionStore` / `entry.metadata` are checked first as in the original; the
//!   attachment entry's metadata is required in Rust, the message entry's optional.

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_store_port::{
    CreatedTime, MessageInfo, MessagePart, MessageProjectionAnchor, MessageSemantics,
    MessageSemanticsKind, MessageSemanticsOrigin, MessageVisibility, StartEndTime, TextPart,
    TextPartType, UiVisibility, UserMessageInfo, UserRole, Visibility,
};
use zc_contracts::interfaces::shared::{MessageId, create_message_id, create_part_id};
use zc_contracts::model::index::model_message_content_to_text;
use zc_contracts::model::model::Model;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};
use zc_shared::model_selection::ModelSelection;

use crate::agent::message_history::{RuntimeMessageEntry, RuntimeMessageMetadata};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::config::on_runtime::{get_session_model_selection, get_tools};
use crate::runtime::methods::message_persistence::{persist_message, persist_part};
use crate::runtime::types::RuntimeError;

/// The `options` of `persistRuntimeReminderMessage`.
#[derive(Clone, Default)]
pub struct PersistRuntimeReminderMessageOptions {
    /// `created`.
    pub created: Option<i64>,
    /// `model`.
    pub model: Option<std::sync::Arc<dyn Model>>,
    /// `anchor`.
    pub anchor: Option<MessageProjectionAnchor>,
}

/// `persistRuntimeReminderMessage(entry, traceContext, options = {})`.
pub fn persist_runtime_reminder_message(
    runtime: &AgentRuntime,
    entry: &RuntimeMessageEntry,
    trace_context: &TraceContext,
    options: PersistRuntimeReminderMessageOptions,
) -> Result<Option<MessageId>, RuntimeError> {
    let (has_store, session_id, agent_name, system_prompt) = {
        let internal = runtime.lock();
        (
            internal.session_store.is_some(),
            internal.session_id.clone(),
            internal.config.agent_name.clone(),
            internal.config.system_prompt.clone(),
        )
    };
    let metadata = match entry {
        RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
        RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
    };
    let Some(metadata) = metadata.filter(|_| has_store) else {
        return Ok(None);
    };
    let content = match entry {
        RuntimeMessageEntry::Attachment(entry) => Some(entry.content.clone()),
        RuntimeMessageEntry::Message(entry) => metadata
            .tool_search_announcement
            .as_ref()
            .map(|_| model_message_content_to_text(&entry.message.content)),
    };
    let Some(content) = content else {
        return Ok(None);
    };

    let created = options
        .created
        .unwrap_or_else(|| SystemClock::new().wall_ms());
    let message_id = create_message_id(None);
    let persisted = persist_reminder_rows(
        runtime,
        ReminderRows {
            message_id: &message_id,
            session_id: &session_id,
            created,
            agent_name,
            system_prompt,
            metadata,
            content,
            options: &options,
        },
        trace_context,
    );
    match persisted {
        Ok(()) => Ok(Some(message_id)),
        Err(error) => {
            remove_runtime_persistence_messages_best_effort(
                runtime,
                std::slice::from_ref(&message_id),
                trace_context,
            );
            Err(error)
        }
    }
}

/// The values the `try` block of `persistRuntimeReminderMessage` writes.
struct ReminderRows<'a> {
    message_id: &'a MessageId,
    session_id: &'a String,
    created: i64,
    agent_name: Option<String>,
    system_prompt: Option<String>,
    metadata: &'a RuntimeMessageMetadata,
    content: String,
    options: &'a PersistRuntimeReminderMessageOptions,
}

/// The `try` block of `persistRuntimeReminderMessage`: the message, then its text part.
fn persist_reminder_rows(
    runtime: &AgentRuntime,
    rows: ReminderRows<'_>,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let mut tools = Map::new();
    for tool in get_tools(runtime, None)? {
        tools.insert(tool.name.clone(), Value::Bool(true));
    }
    let source = serde_json::to_value(rows.metadata.source)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned));
    let message = MessageInfo::User(UserMessageInfo {
        id: rows.message_id.clone(),
        session_id: rows.session_id.clone(),
        role: UserRole::default(),
        time: CreatedTime {
            created: rows.created,
        },
        format: None,
        summary: None,
        agent: rows.agent_name.unwrap_or_else(|| "zcode-agent".to_owned()),
        metadata: Some(reminder_part_metadata(rows.metadata)),
        model_selection: resolve_persisted_reminder_model(runtime, rows.options.model.as_deref()),
        system: rows.system_prompt,
        context_snapshot: None,
        semantics: Some(MessageSemantics {
            origin: MessageSemanticsOrigin::AgentRuntime,
            kind: MessageSemanticsKind::SystemReminder,
            source,
            command_name: None,
            ui_visibility: UiVisibility::Hidden,
            provider_visibility: Visibility::Visible,
            transcript_visibility: Visibility::Hidden,
        }),
        anchor: rows.options.anchor.clone(),
        source: None,
        synthetic: Some(true),
        tools: Some(tools),
        visibility: Some(MessageVisibility::ModelOnly),
        extra: Map::new(),
    });
    persist_message(runtime, &message, trace_context, None)?;
    persist_part(
        runtime,
        &MessagePart::Text(TextPart {
            id: create_part_id(None),
            session_id: rows.session_id.clone(),
            message_id: rows.message_id.clone(),
            type_: TextPartType::default(),
            text: rows.content,
            synthetic: Some(true),
            ignored: None,
            time: Some(StartEndTime {
                start: rows.created,
                end: Some(rows.created),
            }),
            metadata: Some(reminder_part_metadata(rows.metadata)),
            extra: Map::new(),
        }),
        trace_context,
        None,
    )
}

/// `resolvePersistedReminderModel(runtime, model?)`.
pub fn resolve_persisted_reminder_model(
    runtime: &AgentRuntime,
    model: Option<&dyn Model>,
) -> Option<ModelSelection> {
    if let Some(model) = model {
        return Some(ModelSelection {
            provider_id: model.provider_id().to_string(),
            model_id: model.model_id().to_string(),
            options: None,
        });
    }
    get_session_model_selection(runtime).map(|selection| ModelSelection {
        provider_id: selection.provider_id,
        model_id: selection.model_id,
        options: None,
    })
}

/// `removeRuntimePersistenceMessagesBestEffort(messageIds, traceContext)`.
pub fn remove_runtime_persistence_messages_best_effort(
    runtime: &AgentRuntime,
    message_ids: &[MessageId],
    trace_context: &TraceContext,
) {
    let (session_store, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return;
    };
    let mut seen: Vec<&MessageId> = Vec::new();
    for rollback_message_id in message_ids {
        if seen.contains(&rollback_message_id) {
            continue;
        }
        seen.push(rollback_message_id);
        if let Err(cleanup_error) = session_store.remove_message(&session_id, rollback_message_id)
            && let Some(logger) = &logger
        {
            logger.warn(
                "Runtime message persistence cleanup failed",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "errorMessage": cleanup_error.to_string(),
                        "event": "runtime.persistence.cleanup_failed",
                        "messageId": rollback_message_id,
                        "module": "core.runtime",
                    }),
                )),
            );
        }
    }
}

/// `reminderPartMetadata(runtimeMessage)`.
fn reminder_part_metadata(runtime_message: &RuntimeMessageMetadata) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        "runtimeMessage".to_owned(),
        serde_json::to_value(runtime_message).unwrap_or(Value::Null),
    );
    map.insert(
        "source".to_owned(),
        serde_json::to_value(runtime_message.source).unwrap_or(Value::Null),
    );
    map.insert("visibility".to_owned(), json!("model-only"));
    map
}
