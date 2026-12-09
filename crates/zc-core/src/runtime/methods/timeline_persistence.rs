//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/timeline-persistence.ts` (167
//! lines): the pending model change and its timeline separator, and persisting an assistant
//! timeline part of a session.
//!
//! Every function compiles (seventh run: the getters are `config::on_runtime`).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every call of another runtime method; such a call is
//! the callee file's free function (ruling on R-T5-15). The draft of a
//! timeline part is read and completed as JSON (`{ ...options.timeline, id, sessionID,
//! messageID, type: "timeline" } as TimelinePart`), then read back as the contracts'
//! `MessagePart`; a draft that does not make a timeline part is the `TypeError` of that read.
//! `Date.now()` is the system clock's wall time.

use zc_contracts::interfaces::shared::create_part_id;
use zc_rt::{Clock, SystemClock};
use zc_shared::model_selection::ModelSelection;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_turn_methods::PendingModelChangeInput;
use crate::runtime::types::PendingModelChangeTimeline;

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{
    AssistantMessageInfo, AssistantPath, AssistantRole, AssistantTime, MessageInfo, MessagePart,
    MessageSemantics, MessageSemanticsKind, MessageSemanticsOrigin, TimelinePartDraft,
    UiVisibility, Visibility,
};
use zc_contracts::interfaces::shared::create_message_id;
use zc_contracts::model::index::{create_model_id, create_model_provider_id};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::{Map, Value, json};

use crate::runtime::helpers::tool_result::empty_token_usage_info;
use crate::runtime::internal_turn_methods::{
    PersistAssistantTimelinePartOptions, PersistedTimelinePart,
};
use crate::runtime::methods::config::on_runtime::{get_plan_enabled, get_session_model_selection};
use crate::runtime::methods::message_persistence::{persist_message, persist_part};
use crate::runtime::types::RuntimeError;

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

/// `recordPendingModelChange(input)`.
pub fn record_pending_model_change(runtime: &AgentRuntime, input: PendingModelChangeInput) {
    let mut internal = runtime.lock();
    let existing = internal.pending_model_change_timeline.clone();
    let from_model = existing
        .as_ref()
        .and_then(|existing| existing.from_model.clone())
        .or(input.from_model);
    let from_model_label = existing
        .as_ref()
        .and_then(|existing| existing.from_model_label.clone())
        .or(input.from_model_label);
    if let Some(from_model) = &from_model
        && is_same_model_selection(from_model, &input.to_model)
    {
        internal.pending_model_change_timeline = None;
        return;
    }
    internal.pending_model_change_timeline = Some(PendingModelChangeTimeline {
        created_at: existing
            .as_ref()
            .map_or_else(now_ms, |existing| existing.created_at),
        from_model,
        from_model_label,
        request_id: existing.as_ref().map_or_else(
            || create_part_id(None),
            |existing| existing.request_id.clone(),
        ),
        to_model: input.to_model,
        to_model_label: input.to_model_label,
    });
}

/// The `{ providerId, modelId, options?, label }` of a model change timeline.
fn timeline_model(selection: &ModelSelection, label: String) -> Value {
    let mut model = Map::new();
    model.insert("providerId".to_string(), json!(selection.provider_id));
    model.insert("modelId".to_string(), json!(selection.model_id));
    if let Some(options) = &selection.options {
        model.insert(
            "options".to_string(),
            serde_json::to_value(options).expect("model options serialize to JSON"),
        );
    }
    model.insert("label".to_string(), json!(label));
    Value::Object(model)
}

/// `persistPendingModelChangeTimeline(traceContext)`.
pub fn persist_pending_model_change_timeline(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (pending, session_id, latest_conversation_message_id) = {
        let mut internal = runtime.lock();
        let Some(pending) = internal.pending_model_change_timeline.take() else {
            return Ok(());
        };
        (
            pending,
            internal.session_id.clone(),
            internal.latest_conversation_message_id.clone(),
        )
    };

    let created = now_ms();
    let timeline: TimelinePartDraft = serde_json::from_value(json!({
        "timelineType": "model_change",
        "display": "separator",
        "status": "completed",
        "anchorMessageId": latest_conversation_message_id,
        "fromModel": pending.from_model.as_ref().map(|from_model| timeline_model(
            from_model,
            pending
                .from_model_label
                .clone()
                .unwrap_or_else(|| format_model_selection_label(from_model)),
        )),
        "toModel": timeline_model(&pending.to_model, pending.to_model_label.clone()),
        "time": {
            "start": created,
            "end": created,
        },
    }))
    .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
    persist_assistant_timeline_part_for_session(
        runtime,
        PersistAssistantTimelinePartOptions {
            session_id,
            message_id: Some(create_message_id(Some(&format!(
                "{}_message",
                pending.request_id
            )))),
            part_id: Some(create_part_id(Some(&format!(
                "{}_timeline",
                pending.request_id
            )))),
            parent_id: latest_conversation_message_id,
            created: Some(created),
            completed: Some(created),
            finish: Some("completed".to_string()),
            timeline,
            trace_context: trace_context.clone(),
        },
    )?;
    Ok(())
}

/// `persistAssistantTimelinePartForSession(options)`.
pub fn persist_assistant_timeline_part_for_session(
    runtime: &AgentRuntime,
    options: PersistAssistantTimelinePartOptions,
) -> Result<PersistedTimelinePart, RuntimeError> {
    let (has_store, latest_conversation_message_id, mode, agent_name, cwd, root) = {
        let internal = runtime.lock();
        (
            internal.session_store.is_some(),
            internal.latest_conversation_message_id.clone(),
            internal.config.mode,
            internal.config.agent_name.clone(),
            internal.working_directory.clone(),
            internal.workspace_root.clone(),
        )
    };
    if !has_store {
        return Ok(PersistedTimelinePart {
            message_id: options
                .message_id
                .unwrap_or_else(|| create_message_id(None)),
            part_id: options.part_id.unwrap_or_else(|| create_part_id(None)),
        });
    }

    let message_id = options
        .message_id
        .clone()
        .unwrap_or_else(|| create_message_id(None));
    let part_id = options
        .part_id
        .clone()
        .unwrap_or_else(|| create_part_id(None));
    let timeline =
        serde_json::to_value(&options.timeline).expect("a timeline draft serializes to JSON");
    let timeline_time = timeline.get("time");
    let created = options
        .created
        .or_else(|| {
            timeline_time
                .and_then(|time| time.get("start"))
                .and_then(Value::as_i64)
        })
        .unwrap_or_else(now_ms);
    let selection = get_session_model_selection(runtime);
    let model_id = selection
        .as_ref()
        .map(|selection| create_model_id(&selection.model_id))
        .transpose()
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    let provider_id = selection
        .as_ref()
        .map(|selection| create_model_provider_id(&selection.provider_id))
        .transpose()
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    let mode = serde_json::to_value(mode.unwrap_or(CollaborationMode::Build))
        .ok()
        .and_then(|mode| mode.as_str().map(str::to_string))
        .unwrap_or_else(|| "build".to_string());
    persist_message(
        runtime,
        &MessageInfo::Assistant(AssistantMessageInfo {
            id: message_id.clone(),
            session_id: options.session_id.clone(),
            role: AssistantRole::default(),
            time: AssistantTime {
                created,
                completed: options.completed.or_else(|| {
                    timeline_time
                        .and_then(|time| time.get("end"))
                        .and_then(Value::as_i64)
                }),
            },
            error: None,
            parent_id: options
                .parent_id
                .clone()
                .or(latest_conversation_message_id)
                .unwrap_or_else(|| message_id.clone()),
            model_id,
            provider_id,
            mode,
            plan_enabled: Some(get_plan_enabled(runtime)),
            agent: agent_name.unwrap_or_else(|| "zcode-agent".to_string()),
            path: AssistantPath { cwd, root },
            summary: None,
            cost: 0.0,
            tokens: empty_token_usage_info(),
            structured: None,
            reasoning_level: None,
            finish: options.finish.clone().or_else(|| {
                timeline
                    .get("status")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            }),
            semantics: Some(MessageSemantics {
                origin: MessageSemanticsOrigin::System,
                kind: MessageSemanticsKind::TimelineEvent,
                source: None,
                command_name: None,
                ui_visibility: UiVisibility::Visible,
                provider_visibility: Visibility::Hidden,
                transcript_visibility: Visibility::Visible,
            }),
            anchor: None,
            metadata: None,
            extra: Map::new(),
        }),
        &options.trace_context,
        None,
    )?;
    let mut part = match timeline {
        Value::Object(part) => part,
        _ => Map::new(),
    };
    part.insert("id".to_string(), json!(part_id));
    part.insert("sessionID".to_string(), json!(options.session_id));
    part.insert("messageID".to_string(), json!(message_id));
    part.insert("type".to_string(), json!("timeline"));
    let part: MessagePart = serde_json::from_value(Value::Object(part))
        .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
    persist_part(runtime, &part, &options.trace_context, None)?;

    Ok(PersistedTimelinePart {
        message_id,
        part_id,
    })
}

/// `isSameModelSelection(left, right)`: provider, model and reasoning level.
fn is_same_model_selection(left: &ModelSelection, right: &ModelSelection) -> bool {
    left.provider_id == right.provider_id
        && left.model_id == right.model_id
        && left
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.as_ref())
            == right
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.as_ref())
}

/// `formatModelSelectionLabel(selection)`: `provider/model`.
fn format_model_selection_label(selection: &ModelSelection) -> String {
    format!("{}/{}", selection.provider_id, selection.model_id)
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `timeline.*`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    fn selection(provider_id: &str, model_id: &str) -> ModelSelection {
        ModelSelection {
            provider_id: provider_id.to_string(),
            model_id: model_id.to_string(),
            options: None,
        }
    }

    #[test]
    fn a_pending_change_keeps_its_origin_until_it_returns_there() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        record_pending_model_change(
            &runtime,
            PendingModelChangeInput {
                from_model: Some(selection("a", "one")),
                from_model_label: Some("One".to_string()),
                to_model: selection("b", "two"),
                to_model_label: "Two".to_string(),
            },
        );
        let first = runtime
            .lock()
            .pending_model_change_timeline
            .clone()
            .unwrap();
        assert_eq!(first.from_model, Some(selection("a", "one")));
        assert_eq!(first.from_model_label.as_deref(), Some("One"));
        assert_eq!(first.to_model, selection("b", "two"));
        assert_eq!(first.to_model_label, "Two");
        assert!(first.request_id.starts_with("part_"));

        record_pending_model_change(
            &runtime,
            PendingModelChangeInput {
                from_model: None,
                from_model_label: None,
                to_model: selection("c", "three"),
                to_model_label: "Three".to_string(),
            },
        );
        let second = runtime
            .lock()
            .pending_model_change_timeline
            .clone()
            .unwrap();
        assert_eq!(second.from_model, Some(selection("a", "one")));
        assert_eq!(second.from_model_label.as_deref(), Some("One"));
        assert_eq!(second.to_model, selection("c", "three"));
        assert_eq!(second.to_model_label, "Three");
        assert_eq!(second.created_at, first.created_at);
        assert_eq!(second.request_id, first.request_id);

        record_pending_model_change(
            &runtime,
            PendingModelChangeInput {
                from_model: None,
                from_model_label: None,
                to_model: selection("a", "one"),
                to_model_label: "One again".to_string(),
            },
        );
        assert!(runtime.lock().pending_model_change_timeline.is_none());
    }
}
