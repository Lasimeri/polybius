//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/message-persistence.ts` (394
//! lines): persisting the user prompt (with the atomic promotion of a ledger input), synthetic
//! user notices, assistant messages, single messages and parts, and rebuilding the projection
//! from the event store.
//!
//! The whole file compiles (tenth run: `persist_user_prompt`,
//! `persist_synthetic_user_notice` and `persist_synthetic_user_notice_for_session` un-gated
//! after lane t8's `resolve_tool_search_mode` landed).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every port call and every call of another runtime
//! method; a call of another runtime method is the callee file's free function with the runtime
//! as first argument (ruling on R-T5-15, lanes/RUNTIME-CYCLE-2026-12-07.md). `Object.fromEntries(tools.map(...))` is a JSON object in the
//! tools' order. `Date.now()` is the system clock's wall time. A conditional spread keeps
//! JavaScript truthiness (an empty client id adds no key). `createModelProviderId` /
//! `createModelId` throw on an invalid id; the error is the thrown `Error`'s message.

use zc_contracts::interfaces::session_port::SessionProjection;
use zc_contracts::interfaces::session_store_port::{CopyFrom, MessageInfo, MessagePart};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::json;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::types::RuntimeError;

use std::sync::Arc;

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{
    AssistantErrorInfo, AssistantMessageInfo, AssistantPath, AssistantRole, AssistantTime,
    MessageSemantics, MessageSemanticsKind, MessageSemanticsOrigin, UiVisibility, Visibility,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::model::index::{create_model_id, create_model_provider_id};
use zc_contracts::model::model::Model;
use zc_json::value::{Map, Value};

use crate::runtime::helpers::tool_result::empty_token_usage_info;
use crate::runtime::internal_turn_methods::AssistantMessageUpdate;
use crate::runtime::methods::config::on_runtime::{get_plan_enabled, get_session_model_selection};
use crate::runtime::methods::projection_anchor::build_projection_anchor;

use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::context_source_port::EnvInfo;
use zc_contracts::interfaces::session_store_port::{
    CreatedTime, FilePart, FilePartType, MessageAnchorOrigin, MessageContextSnapshot,
    MessageVisibility, SessionStoreOptionalMethod, StartEndTime, TextPart, TextPartType,
    UserMessageInfo, UserRole,
};
use zc_contracts::interfaces::shared::create_part_id;
use zc_rt::{Clock, SystemClock};

use crate::runtime::helpers::conversation_quotes::with_conversation_quotes;
use crate::runtime::internal_turn_methods::{
    PersistSyntheticUserNoticeForSessionOptions, PersistUserPromptOptions, SteerDelivery,
};
use crate::runtime::methods::config::on_runtime::get_tools;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::input_intent_persistence::{
    InputDispatchState, build_persisted_conversation_input_intent,
};
use crate::runtime::methods::projection_anchor::map_synthetic_source_to_anchor_origin;
use crate::runtime::methods::synthetic_notice_metadata::{
    build_synthetic_user_notice_message_metadata, build_synthetic_user_notice_part_metadata,
    build_synthetic_user_notice_semantics,
};
use crate::runtime::types::ResolvedTurnAttachment;

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("contract values serialize to JSON")
}

/// `Object.fromEntries(this.getTools().map((tool) => [tool.name, true]))`; what `getTools`
/// throws propagates.
fn tool_flags(runtime: &AgentRuntime) -> Result<Map<String, Value>, RuntimeError> {
    let mut tools = Map::new();
    for tool in get_tools(runtime, None)? {
        tools.insert(tool.name.clone(), Value::Bool(true));
    }
    Ok(tools)
}

/// `this.config.mode ?? "build"` as its literal.
fn mode_literal(mode: Option<CollaborationMode>) -> String {
    to_json(&mode.unwrap_or(CollaborationMode::Build))
        .as_str()
        .unwrap_or("build")
        .to_string()
}

/// `persistUserPrompt(messageID, input, attachments, traceContext, options?)`.
pub fn persist_user_prompt(
    runtime: &AgentRuntime,
    message_id: &MessageId,
    input: &str,
    attachments: Option<&[ResolvedTurnAttachment]>,
    trace_context: &TraceContext,
    options: Option<PersistUserPromptOptions>,
) -> Result<(), RuntimeError> {
    let options = options.unwrap_or_default();
    let (session_store, session_id, agent_name, env_info, system_prompt, logger) = {
        let mut internal = runtime.lock();
        internal.latest_conversation_message_id = Some(message_id.clone());
        let Some(session_store) = internal.session_store.clone() else {
            return Ok(());
        };
        (
            session_store,
            internal.session_id.clone(),
            internal.config.agent_name.clone(),
            internal.config.env_info.clone(),
            internal.config.system_prompt.clone(),
            internal.logger.clone(),
        )
    };

    let created = SystemClock::new().wall_ms();
    let tools = tool_flags(runtime)?;
    let conversation_input_intent = build_persisted_conversation_input_intent(
        input,
        options.intent.as_ref(),
        InputDispatchState::Drained,
    );
    let input_client_id = match &options.intent {
        Some(intent) => Some(intent.client_id.clone()),
        None => options.client_id.clone(),
    }
    .filter(|client_id| !client_id.is_empty());
    let has_metadata = options.input_presentation.is_some()
        || options.steer_delivery.is_some()
        || options
            .client_id
            .as_ref()
            .is_some_and(|client_id| !client_id.is_empty())
        || options.intent.is_some()
        || options.execution_kind.is_some()
        || options.epilogue_start.is_some();
    let metadata = has_metadata.then(|| {
        let mut metadata = Map::new();
        if let Some(steer_delivery) = options.steer_delivery {
            metadata.insert(
                "turnSteerDelivery".to_string(),
                json!(match steer_delivery {
                    SteerDelivery::Guide => "guide",
                    SteerDelivery::Queue => "queue",
                }),
            );
        }
        if let Some(input_presentation) = &options.input_presentation {
            metadata.insert("inputPresentation".to_string(), to_json(input_presentation));
        }
        if let Some(intent) = &options.intent {
            metadata.insert("inputIntent".to_string(), to_json(intent));
        }
        if let Some(conversation_input_intent) = &conversation_input_intent {
            metadata.insert(
                "conversationInputIntent".to_string(),
                Value::Object(conversation_input_intent.clone()),
            );
        }
        if let Some(input_client_id) = &input_client_id {
            metadata.insert("inputClientId".to_string(), json!(input_client_id));
        }
        if let Some(execution_kind) = &options.execution_kind {
            metadata.insert("executionKind".to_string(), to_json(execution_kind));
        }
        if let Some(highspeed) = options
            .intent
            .as_ref()
            .and_then(|intent| intent.highspeed.as_ref())
        {
            metadata.insert("highspeed".to_string(), to_json(highspeed));
        }
        if let Some(epilogue_start) = options.epilogue_start {
            metadata.insert("epilogueStart".to_string(), json!(epilogue_start));
        }
        metadata
    });
    let source_command_id = options
        .intent
        .as_ref()
        .map(|intent| intent.source_command_id.clone())
        .or_else(|| options.source_command_id.clone());
    let message = MessageInfo::User(UserMessageInfo {
        id: message_id.clone(),
        session_id: session_id.clone(),
        role: UserRole::default(),
        time: CreatedTime { created },
        format: None,
        summary: None,
        agent: agent_name.unwrap_or_else(|| "zcode-agent".to_string()),
        metadata,
        model_selection: get_session_model_selection(runtime),
        system: system_prompt,
        context_snapshot: build_persisted_context_snapshot(env_info.as_ref()),
        semantics: Some(MessageSemantics {
            origin: MessageSemanticsOrigin::RealUser,
            kind: MessageSemanticsKind::UserPrompt,
            source: None,
            command_name: None,
            ui_visibility: UiVisibility::Visible,
            provider_visibility: Visibility::Visible,
            transcript_visibility: Visibility::Visible,
        }),
        anchor: build_projection_anchor(
            trace_context,
            Some(MessageAnchorOrigin::RealUser),
            source_command_id.as_deref(),
        ),
        source: None,
        synthetic: None,
        tools: Some(tools),
        visibility: None,
        extra: Map::new(),
    });
    let mut parts: Vec<MessagePart> = vec![MessagePart::Text(TextPart {
        id: create_part_id(None),
        session_id: session_id.clone(),
        message_id: message_id.clone(),
        type_: TextPartType::default(),
        text: with_conversation_quotes(
            input,
            options
                .intent
                .as_ref()
                .and_then(|intent| intent.conversation_quotes.as_deref()),
            options
                .intent
                .as_ref()
                .and_then(|intent| intent.bot_group_source.as_ref()),
        ),
        synthetic: None,
        ignored: None,
        time: Some(StartEndTime {
            start: created,
            end: Some(created),
        }),
        metadata: None,
        extra: Map::new(),
    })];
    for attachment in attachments.unwrap_or_default() {
        parts.push(MessagePart::File(FilePart {
            id: create_part_id(None),
            session_id: session_id.clone(),
            message_id: message_id.clone(),
            type_: FilePartType::default(),
            mime: attachment.mime.clone(),
            filename: attachment.filename.clone(),
            url: attachment.url.clone(),
            source: attachment.source.clone(),
            metadata: Some(attachment.metadata.clone()),
            extra: Map::new(),
        }));
    }

    if let Some(session_input_id) = options
        .session_input_id
        .as_ref()
        .filter(|session_input_id| !session_input_id.is_empty())
        && session_store.implements(SessionStoreOptionalMethod::PromoteSessionInput)
    {
        session_store.promote_session_input(session_input_id, &session_id, &message, &parts)?;
        if let Some(logger) = &logger {
            logger.debug(
                "Session input promoted",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "session_input.promoted",
                        "messageId": message_id,
                        "module": "core.runtime",
                        "sessionInputId": session_input_id,
                        "status": "completed",
                    }),
                )),
            );
        }
        let source_command_id = options
            .intent
            .as_ref()
            .map(|intent| intent.source_command_id.clone())
            .or_else(|| options.source_command_id.clone())
            .unwrap_or_else(|| session_input_id.clone());
        // The event is sent after the promotion transaction committed: only at this boundary
        // may the gateway release the live-input pin. Released at the queue removal /
        // TurnStarted, LRU churn could turn commands/query into unknown before the transcript
        // is persisted and run the same input twice.
        let event = create_event(
            runtime,
            SessionEventType::SessionInputPromoted,
            json!({
                "pendingInputId": session_input_id,
                "sourceCommandId": source_command_id,
                "messageId": message_id,
            }),
            trace_context,
        );
        append_event(runtime, event, trace_context)?;
        return Ok(());
    }

    persist_message(runtime, &message, trace_context, None)?;
    for part in &parts {
        persist_part(runtime, part, trace_context, None)?;
    }
    Ok(())
}

/// `persistSyntheticUserNotice(messageID, text, traceContext)`.
pub fn persist_synthetic_user_notice(
    runtime: &AgentRuntime,
    message_id: &MessageId,
    text: &str,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let session_id = runtime.lock().session_id.clone();
    persist_synthetic_user_notice_for_session(
        runtime,
        PersistSyntheticUserNoticeForSessionOptions {
            message_id: message_id.clone(),
            session_id,
            source:
                zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource::Rewind,
            text: text.to_string(),
            trace_context: trace_context.clone(),
            metadata: None,
            visibility: None,
        },
    )
}

/// `persistSyntheticUserNoticeForSession(options)`.
pub fn persist_synthetic_user_notice_for_session(
    runtime: &AgentRuntime,
    options: PersistSyntheticUserNoticeForSessionOptions,
) -> Result<(), RuntimeError> {
    let (agent_name, system_prompt) = {
        let mut internal = runtime.lock();
        if options.session_id == internal.session_id {
            internal.latest_conversation_message_id = Some(options.message_id.clone());
        }
        if internal.session_store.is_none() {
            return Ok(());
        }
        (
            internal.config.agent_name.clone(),
            internal.config.system_prompt.clone(),
        )
    };

    let created = SystemClock::new().wall_ms();
    let visibility = options.visibility.unwrap_or(MessageVisibility::ModelOnly);
    let message_metadata = build_synthetic_user_notice_message_metadata(
        options.source,
        visibility,
        options.metadata.as_ref(),
    );
    let part_metadata = build_synthetic_user_notice_part_metadata(
        options.source,
        visibility,
        options.metadata.as_ref(),
    );
    let message = MessageInfo::User(UserMessageInfo {
        id: options.message_id.clone(),
        session_id: options.session_id.clone(),
        role: UserRole::default(),
        time: CreatedTime { created },
        format: None,
        summary: None,
        agent: agent_name.unwrap_or_else(|| "zcode-agent".to_string()),
        metadata: Some(message_metadata),
        model_selection: get_session_model_selection(runtime),
        system: system_prompt,
        context_snapshot: None,
        semantics: Some(build_synthetic_user_notice_semantics(
            options.source,
            visibility,
        )),
        anchor: build_projection_anchor(
            &options.trace_context,
            Some(map_synthetic_source_to_anchor_origin(options.source)),
            None,
        ),
        source: Some(options.source),
        synthetic: Some(true),
        tools: Some(tool_flags(runtime)?),
        visibility: Some(visibility),
        extra: Map::new(),
    });
    persist_message(runtime, &message, &options.trace_context, None)?;
    persist_part(
        runtime,
        &MessagePart::Text(TextPart {
            id: create_part_id(None),
            session_id: options.session_id.clone(),
            message_id: options.message_id.clone(),
            type_: TextPartType::default(),
            text: options.text.clone(),
            synthetic: Some(true),
            ignored: None,
            time: Some(StartEndTime {
                start: created,
                end: Some(created),
            }),
            metadata: Some(part_metadata),
            extra: Map::new(),
        }),
        &options.trace_context,
        None,
    )
}

/// `persistAssistantMessage(messageID, parentID, created, update, traceContext, model?)`.
pub fn persist_assistant_message(
    runtime: &AgentRuntime,
    message_id: &MessageId,
    parent_id: &MessageId,
    created: i64,
    update: Option<AssistantMessageUpdate>,
    trace_context: &TraceContext,
    model: Option<&Arc<dyn Model>>,
) -> Result<(), RuntimeError> {
    let (session_id, mode, agent_name, working_directory, workspace_root) = {
        let mut internal = runtime.lock();
        internal.latest_conversation_message_id = Some(message_id.clone());
        internal.latest_assistant_message_id = Some(message_id.clone());
        if let Some(turn_id) = trace_context.turn_id.as_ref().filter(|id| !id.is_empty()) {
            internal.latest_assistant_turn_id = Some(turn_id.clone());
        }
        if internal.session_store.is_none() {
            return Ok(());
        }
        (
            internal.session_id.clone(),
            internal.config.mode,
            internal.config.agent_name.clone(),
            internal.working_directory.clone(),
            internal.workspace_root.clone(),
        )
    };
    let selection = get_session_model_selection(runtime);
    let provider_id = match model {
        Some(model) => Some(model.provider_id().clone()),
        None => selection
            .as_ref()
            .map(|selection| create_model_provider_id(&selection.provider_id))
            .transpose()
            .map_err(|error| RuntimeError::new(error.to_string()))?,
    };
    let model_id = match model {
        Some(model) => Some(model.model_id().clone()),
        None => selection
            .as_ref()
            .map(|selection| create_model_id(&selection.model_id))
            .transpose()
            .map_err(|error| RuntimeError::new(error.to_string()))?,
    };
    let update = update.unwrap_or_default();

    persist_message(
        runtime,
        &MessageInfo::Assistant(AssistantMessageInfo {
            id: message_id.clone(),
            session_id,
            role: AssistantRole::default(),
            time: AssistantTime {
                created,
                completed: update.completed,
            },
            error: update.error.map(|error| AssistantErrorInfo {
                name: error.name,
                data: error.data,
            }),
            parent_id: parent_id.clone(),
            // The default model may change while a request runs; the model request path must
            // pass the model that produced this message explicitly. The default stays only
            // for the existing synthetic / fallback paths that do not go through a model
            // result.
            model_id,
            provider_id,
            mode: mode_literal(mode),
            plan_enabled: Some(get_plan_enabled(runtime)),
            agent: agent_name.unwrap_or_else(|| "zcode-agent".to_string()),
            path: AssistantPath {
                cwd: working_directory,
                // cwd can change with a Bash cd; root must keep the session's initial
                // workspace identity.
                root: workspace_root,
            },
            summary: None,
            cost: 0.0,
            tokens: update.tokens.unwrap_or_else(empty_token_usage_info),
            structured: None,
            reasoning_level: None,
            finish: update.finish,
            semantics: Some(MessageSemantics {
                origin: MessageSemanticsOrigin::AgentRuntime,
                kind: MessageSemanticsKind::AssistantResponse,
                source: None,
                command_name: None,
                ui_visibility: UiVisibility::Visible,
                provider_visibility: Visibility::Visible,
                transcript_visibility: Visibility::Visible,
            }),
            anchor: build_projection_anchor(trace_context, None, None),
            metadata: None,
            extra: Map::new(),
        }),
        trace_context,
        None,
    )
}

/// `persistMessage(input, traceContext, copyFrom?)`.
pub fn persist_message(
    runtime: &AgentRuntime,
    input: &MessageInfo,
    trace_context: &TraceContext,
    copy_from: Option<&CopyFrom>,
) -> Result<(), RuntimeError> {
    let (session_store, logger) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.logger.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(());
    };
    session_store.save_message(input, copy_from)?;
    if let Some(logger) = &logger {
        logger.debug(
            "Session message persisted",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session.message.persisted",
                    "messageId": input.id(),
                    "module": "core.runtime",
                    "role": input.role(),
                    "status": "completed",
                }),
            )),
        );
    }
    Ok(())
}

/// `persistPart(input, traceContext, copyFrom?)`.
pub fn persist_part(
    runtime: &AgentRuntime,
    input: &MessagePart,
    trace_context: &TraceContext,
    copy_from: Option<&CopyFrom>,
) -> Result<(), RuntimeError> {
    let (session_store, logger) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.logger.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(());
    };
    session_store.save_part(input, copy_from)?;
    if let Some(logger) = &logger {
        let (part_id, _, message_id) = input.ids();
        logger.debug(
            "Session part persisted",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session.part.persisted",
                    "messageId": message_id,
                    "module": "core.runtime",
                    "partId": part_id,
                    "partType": input.type_str(),
                    "status": "completed",
                }),
            )),
        );
    }
    Ok(())
}

/// `buildPersistedContextSnapshot(envInfo)`: `{ envInfo: { ...envInfo } }` or nothing.
fn build_persisted_context_snapshot(env_info: Option<&EnvInfo>) -> Option<MessageContextSnapshot> {
    let env_info = env_info?;
    Some(MessageContextSnapshot {
        env_info: Some(env_info.clone()),
    })
}

/// `rebuildProjection()`.
pub fn rebuild_projection(runtime: &AgentRuntime) -> Result<SessionProjection, RuntimeError> {
    let (event_store, session_id) = {
        let internal = runtime.lock();
        (internal.event_store.clone(), internal.session_id.clone())
    };
    let events = event_store.get_events(&session_id)?;
    let reducer = runtime.lock().event_reducer;
    reducer
        .reduce(&events)
        .map_err(|error| RuntimeError::new(error.to_string()))
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// row `message_persistence.rebuild_projection.state`).
#[cfg(test)]
mod runtime_tests {
    use zc_contracts::interfaces::session_port::SessionStatus;

    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn the_projection_of_an_empty_store_is_an_idle_unknown_session() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let projection = rebuild_projection(&runtime).unwrap();
        assert_eq!(projection.id, "unknown");
        assert_eq!(projection.status, SessionStatus::Idle);
        assert_eq!(projection.mode, CollaborationMode::Build);
        assert_eq!(projection.turn_count, 0);
        assert_eq!(projection.total_token_count, 0);
        assert_eq!(projection.context_used, 0);
        assert_eq!(projection.current_turn_id, None);
        assert!(projection.active_tool_calls.is_empty());
    }
}
