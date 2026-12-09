//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/session-title.ts` (419 lines): the
//! detached generation of a session title from the first query, and the custom title.
//!
//! Mapping: `this` is `runtime: &AgentRuntime`; the store is read out of the internal state
//! under one lock and called with the lock released. `this.sessionStore?.x()` with no store
//! answers `undefined`: here `None`/`Ok(())` without a call. The detached generation (`void
//! this.trackResidencyBlockingWork(generation).catch(..)`) is
//! `residency::track_residency_blocking_work_detached` on a named thread holding a weak handle
//! of the runtime (a runtime dropped meanwhile ends the work, as a closed session does).
//! Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessageVisibility, MessageWithParts, SessionInfo, SessionTaskType,
    SessionTitleSource, UpdateSessionInput,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::maybe::Maybe;
use zc_shared::model_selection::ModelSelection;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::internal_methods::SetCustomSessionTitleInput;
use crate::runtime::methods::config::on_runtime::get_session_model_selection;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::title_generation_sidecar::normalize_title_input;
use crate::runtime::types::{ProviderRuntimeHeadersShouldRefreshInput, RuntimeError};

const GENERATED_TITLE_EXPECTED_SOURCES: [SessionTitleSource; 3] = [
    SessionTitleSource::Default,
    SessionTitleSource::FirstInput,
    SessionTitleSource::Generated,
];
const MIN_GENERATED_TITLE_INPUT_CHARS: usize = 10;

/// The options of `maybeStartSessionTitleGeneration`.
#[derive(Debug, Clone, Default)]
pub struct MaybeStartSessionTitleGenerationOptions {
    /// `deferIfProviderRuntimeHeadersRefresh?`.
    pub defer_if_provider_runtime_headers_refresh: Option<bool>,
    /// `goalSummaryTargetID?`.
    pub goal_summary_target_id: Option<String>,
    /// `offPeakExecutionId?`.
    pub off_peak_execution_id: Option<String>,
}

/// The options of `maybeStartSessionTitleGenerationFromSeed`.
#[derive(Debug, Clone)]
pub struct SessionTitleSeedOptions {
    /// `deferIfProviderRuntimeHeadersRefresh?`.
    pub defer_if_provider_runtime_headers_refresh: Option<bool>,
    /// `goalSummaryTargetID?`.
    pub goal_summary_target_id: Option<String>,
    /// `messageID?`.
    pub message_id: Option<MessageId>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `bypassShortInputGuard?`.
    pub bypass_short_input_guard: Option<bool>,
    /// `offPeakExecutionId?`.
    pub off_peak_execution_id: Option<String>,
}

/// `shouldAttemptSessionTitleGeneration(runtime, input, options = {})`.
pub fn should_attempt_session_title_generation(
    runtime: &AgentRuntime,
    input: &str,
    bypass_short_input_guard: Option<bool>,
) -> bool {
    {
        let internal = runtime.lock();
        if internal.session_title_generation_attempted {
            return false;
        }
        let Some(title_generation) = internal.config.title_generation.as_ref() else {
            return false;
        };
        if title_generation.enabled == Some(false) {
            return false;
        }
        if internal.session_store.is_none() {
            return false;
        }
        if internal.config.parent_session_id.is_some() {
            return false;
        }
        if internal
            .config
            .task_type
            .as_ref()
            .is_some_and(|task_type| *task_type != SessionTaskType::Interactive)
        {
            return false;
        }
        if internal.turn_number != 0 {
            return false;
        }
    }
    let normalized_input = normalize_title_input(input);
    if normalized_input.is_empty() {
        return false;
    }
    // A short first input is already a readable title; the generated title sidecar would
    // steadily overwrite a title such as "hi" with a generic "New Coding Session".
    bypass_short_input_guard == Some(true)
        || normalized_input.chars().count() >= MIN_GENERATED_TITLE_INPUT_CHARS
}

/// `shouldDeferSessionTitleForRuntimeHeaders(runtime)`.
pub fn should_defer_session_title_for_runtime_headers(runtime: &AgentRuntime) -> bool {
    let (runtime_headers_port, configured_selection) = {
        let internal = runtime.lock();
        (
            internal.provider_runtime_headers_port.clone(),
            internal
                .config
                .title_generation
                .as_ref()
                .and_then(|config| config.model_selection.clone()),
        )
    };
    let Some(runtime_headers_port) = runtime_headers_port else {
        return false;
    };
    let selection: Option<ModelSelection> =
        configured_selection.or_else(|| get_session_model_selection(runtime));
    let Some(selection) = selection else {
        return true;
    };
    runtime_headers_port
        .should_refresh_before_model_request(&ProviderRuntimeHeadersShouldRefreshInput {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
        })
        .unwrap_or(true)
}

/// `setCustomSessionTitle(input)`: the user renames the session explicitly
/// (`titleSource=custom`). Afterwards the automatic title is skipped (the `custom_title` short
/// circuit of `persistGeneratedSessionTitle`); persisted, then `SessionTitleUpdated` (source
/// custom) for the v4 projection's meta.
pub fn set_custom_session_title(
    runtime: &AgentRuntime,
    input: SetCustomSessionTitleInput,
) -> Result<(), RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let previous = match &session_store {
        Some(store) => store.get_session(&session_id)?,
        None => None,
    };
    let previous_title = previous.map(|session| session.title).unwrap_or_default();
    if let Some(store) = &session_store {
        store.update_session(&UpdateSessionInput {
            id: session_id.clone(),
            title: Some(input.title.clone()),
            title_source: Some(SessionTitleSource::Custom),
            ..UpdateSessionInput::default()
        })?;
    }
    let event = create_event(
        runtime,
        SessionEventType::SessionTitleUpdated,
        json!({
            "previousTitle": previous_title,
            "source": "custom",
            "title": input.title,
        }),
        &input.trace_context,
    );
    append_event(runtime, event, &input.trace_context)
}

/// The input of `persistGeneratedSessionTitle`.
#[derive(Debug, Clone)]
pub struct PersistGeneratedSessionTitleInput {
    /// `messageID`.
    pub message_id: Option<MessageId>,
    /// `modelSelection`.
    pub model_selection: ModelSelection,
    /// `title`.
    pub title: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

fn log_skipped(runtime: &AgentRuntime, trace_context: &TraceContext, reason: &str) {
    let Some(logger) = runtime.lock().logger.clone() else {
        return;
    };
    logger.debug(
        "Session title generation skipped",
        Some(&trace_log_context(
            trace_context,
            json!({
                "event": "session_title_generation.skipped",
                "module": "core.runtime",
                "reason": reason,
            }),
        )),
    );
}

/// `persistGeneratedSessionTitle(input)`.
pub fn persist_generated_session_title(
    runtime: &AgentRuntime,
    input: PersistGeneratedSessionTitleInput,
) -> Result<(), RuntimeError> {
    // The title sidecar now starts concurrently once the first query is stored; the user may
    // edit the first query before the model answers. The session is read again before the
    // write so that an old query's generated title does not overwrite the edited title.
    let Some(session) =
        get_session_for_generated_title(runtime, input.message_id.as_ref(), &input.trace_context)?
    else {
        return Ok(());
    };
    if session.title_source == Some(SessionTitleSource::Custom) {
        log_skipped(runtime, &input.trace_context, "custom_title");
        return Ok(());
    }

    let previous_title = session.title.clone();
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let updated = match &session_store {
        Some(store) => Some(store.update_session(&UpdateSessionInput {
            expected_title_sources: Some(GENERATED_TITLE_EXPECTED_SOURCES.to_vec()),
            id: session_id,
            title: Some(input.title.clone()),
            title_message_id: match &input.message_id {
                Some(message_id) => Maybe::Value(message_id.clone()),
                None => Maybe::Absent,
            },
            title_source: Some(SessionTitleSource::Generated),
            ..UpdateSessionInput::default()
        })?),
        None => None,
    };
    let applied = updated.as_ref().is_some_and(|updated| {
        updated.title == input.title && updated.title_source == Some(SessionTitleSource::Generated)
    });
    if !applied {
        log_skipped(runtime, &input.trace_context, "title_source_changed");
        return Ok(());
    }

    // The old persisted event DTO is not migrated yet; the projection is not exposed again
    // as title-generation configuration.
    let mut payload = Map::new();
    if let Some(message_id) = &input.message_id {
        payload.insert("messageID".into(), json!(message_id));
    }
    payload.insert("previousTitle".into(), json!(previous_title));
    payload.insert("source".into(), json!("generated"));
    payload.insert("title".into(), json!(input.title));
    let event = create_event(
        runtime,
        SessionEventType::SessionTitleUpdated,
        Value::Object(payload),
        &input.trace_context,
    );
    append_event(runtime, event, &input.trace_context)
}

/// `getSessionForGeneratedTitle(messageID, traceContext)`.
fn get_session_for_generated_title(
    runtime: &AgentRuntime,
    message_id: Option<&MessageId>,
    trace_context: &TraceContext,
) -> Result<Option<SessionInfo>, RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let session = match &session_store {
        Some(store) => store.get_session(&session_id)?,
        None => None,
    };
    let Some(session) = session else {
        return Ok(None);
    };
    if session.parent_id.is_some() || session.task_type != SessionTaskType::Interactive {
        return Ok(None);
    }
    if should_skip_generated_title_for_first_query_edit(
        runtime,
        &session,
        message_id,
        trace_context,
    )? {
        return Ok(None);
    }
    Ok(Some(session))
}

/// `shouldSkipGeneratedTitleForFirstQueryEdit(session, messageID, traceContext)`.
fn should_skip_generated_title_for_first_query_edit(
    runtime: &AgentRuntime,
    session: &SessionInfo,
    message_id: Option<&MessageId>,
    trace_context: &TraceContext,
) -> Result<bool, RuntimeError> {
    if !is_suppressed_by_first_query_edit(runtime, session, message_id)? {
        return Ok(false);
    }
    log_skipped(runtime, trace_context, "first_query_edited");
    Ok(true)
}

/// `isSuppressedByFirstQueryEdit(session, messageID)`: editing the first query points the
/// `conversation_rewind` target at the old user message; the old query's title request may
/// record its usage but may no longer write the session title.
fn is_suppressed_by_first_query_edit(
    runtime: &AgentRuntime,
    session: &SessionInfo,
    message_id: Option<&MessageId>,
) -> Result<bool, RuntimeError> {
    if let Some(message_id) = message_id
        && session
            .revert
            .as_ref()
            .and_then(|revert| revert.target_message_id.as_ref())
            == Some(message_id)
    {
        return Ok(true);
    }
    has_edited_first_visible_user_query(runtime, session)
}

/// `hasEditedFirstVisibleUserQuery(session)`.
fn has_edited_first_visible_user_query(
    runtime: &AgentRuntime,
    session: &SessionInfo,
) -> Result<bool, RuntimeError> {
    let Some(revert) = session.revert.as_ref() else {
        return Ok(false);
    };
    if revert.kind.is_none() || revert.target_message_id.is_none() {
        return Ok(false);
    }
    let kept_message_ids: Vec<&MessageId> = revert.kept_message_ids.iter().flatten().collect();
    if kept_message_ids.is_empty() {
        return Ok(true);
    }

    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(store) = session_store else {
        return Ok(false);
    };
    let messages = store.messages(&session_id)?;
    Ok(!messages.iter().any(|message| {
        kept_message_ids.contains(&message.info.id()) && is_visible_real_user_message(message)
    }))
}

/// `isVisibleRealUserMessage(message)`.
fn is_visible_real_user_message(message: &MessageWithParts) -> bool {
    match &message.info {
        MessageInfo::User(info) => {
            info.synthetic != Some(true) && info.visibility != Some(MessageVisibility::ModelOnly)
        }
        MessageInfo::Assistant(_) => false,
    }
}

// The starts over the runtime.
pub use on_runtime::*;

mod on_runtime {
    use serde_json::json;
    use zc_contracts::interfaces::session_store_port::{SessionTaskType, SessionTitleSource};
    use zc_contracts::interfaces::shared::MessageId;
    use zc_contracts::tracing::tracer::TraceContext;

    use super::{
        MaybeStartSessionTitleGenerationOptions, PersistGeneratedSessionTitleInput,
        SessionTitleSeedOptions, persist_generated_session_title,
        should_attempt_session_title_generation, should_defer_session_title_for_runtime_headers,
        should_skip_generated_title_for_first_query_edit,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::trace_log_context;
    use crate::runtime::internal_methods::SessionTitleFromExternalInputOptions;
    use crate::runtime::methods::goal_summary_title::{
        PersistFallbackGoalSummaryTitleInput, PersistGeneratedGoalSummaryTitleInput,
        persist_fallback_goal_summary_title, persist_generated_goal_summary_title,
    };
    use crate::runtime::methods::residency::track_residency_blocking_work_detached;
    use crate::runtime::methods::title_generation_sidecar::{
        GenerateTitleCandidateOptions, SESSION_TITLE_QUERY_SOURCE, TitleModelContext,
        generate_title_candidate, retain_title_model_context,
    };
    use crate::runtime::types::RuntimeError;

    /// `maybeStartSessionTitleGeneration(input, messageID, traceContext, options?)`.
    pub fn maybe_start_session_title_generation(
        runtime: &AgentRuntime,
        input: &str,
        message_id: &MessageId,
        trace_context: &TraceContext,
        options: Option<MaybeStartSessionTitleGenerationOptions>,
    ) -> bool {
        let options = options.unwrap_or_default();
        maybe_start_session_title_generation_from_seed(
            runtime,
            input,
            SessionTitleSeedOptions {
                defer_if_provider_runtime_headers_refresh: options
                    .defer_if_provider_runtime_headers_refresh,
                goal_summary_target_id: options.goal_summary_target_id,
                off_peak_execution_id: options.off_peak_execution_id,
                message_id: Some(message_id.clone()),
                trace_context: trace_context.clone(),
                bypass_short_input_guard: None,
            },
        )
    }

    /// `maybeStartDeferredSessionTitleGeneration(input, messageID, traceContext,
    /// offPeakExecutionId?)`.
    pub fn maybe_start_deferred_session_title_generation(
        runtime: &AgentRuntime,
        input: &str,
        message_id: &MessageId,
        trace_context: &TraceContext,
        off_peak_execution_id: Option<String>,
    ) -> bool {
        maybe_start_session_title_generation_from_seed(
            runtime,
            input,
            SessionTitleSeedOptions {
                defer_if_provider_runtime_headers_refresh: None,
                goal_summary_target_id: None,
                message_id: Some(message_id.clone()),
                trace_context: trace_context.clone(),
                bypass_short_input_guard: None,
                off_peak_execution_id,
            },
        )
    }

    /// `maybeStartSessionTitleGenerationFromExternalInput(input, options?)`: protocol commands
    /// such as /goal do not go through executeTurn, but the objective is still the first
    /// visible intent. The title seed is reused without persisting a user message, so title
    /// generation does not pollute the chat transcript.
    pub fn maybe_start_session_title_generation_from_external_input(
        runtime: &AgentRuntime,
        input: &str,
        options: Option<SessionTitleFromExternalInputOptions>,
    ) {
        let options = options.unwrap_or_default();
        let trace_context = options
            .trace_context
            .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
        maybe_start_session_title_generation_from_seed(
            runtime,
            input,
            SessionTitleSeedOptions {
                defer_if_provider_runtime_headers_refresh: None,
                goal_summary_target_id: options.goal_summary_target_id,
                message_id: None,
                trace_context,
                bypass_short_input_guard: Some(true),
                off_peak_execution_id: None,
            },
        );
    }

    fn warn(
        runtime: &AgentRuntime,
        message: &str,
        trace_context: &TraceContext,
        event: &str,
        error: &RuntimeError,
    ) {
        if let Some(logger) = runtime.lock().logger.clone() {
            logger.warn(
                message,
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "errorMessage": error.message(),
                        "event": event,
                        "module": "core.runtime",
                        "status": "failed",
                    }),
                )),
            );
        }
    }

    /// `maybeStartSessionTitleGenerationFromSeed(input, options)`.
    fn maybe_start_session_title_generation_from_seed(
        runtime: &AgentRuntime,
        input: &str,
        options: SessionTitleSeedOptions,
    ) -> bool {
        if !should_attempt_session_title_generation(
            runtime,
            input,
            options.bypass_short_input_guard,
        ) {
            return false;
        }
        if options.defer_if_provider_runtime_headers_refresh == Some(true)
            && should_defer_session_title_for_runtime_headers(runtime)
        {
            // The first message's title generation shares the runtime model with the main
            // message. A provider whose runtime headers need refreshing sends the main turn
            // first and fills the title in asynchronously afterwards.
            return false;
        }
        runtime.lock().session_title_generation_attempted = true;
        let model_context =
            retain_title_model_context(runtime, options.off_peak_execution_id.as_deref());

        let weak = runtime.weak();
        let input = input.to_string();
        let _settled = track_residency_blocking_work_detached(
            runtime,
            "session-title-generation",
            move || {
                let Some(runtime) = weak.upgrade() else {
                    model_context.release();
                    return;
                };
                let generated = generate_and_persist_session_title(
                    &runtime,
                    &input,
                    options.message_id.clone(),
                    &options.trace_context,
                    options.goal_summary_target_id.clone(),
                    Some(model_context.clone()),
                );
                let fallback = match generated {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        warn(
                            &runtime,
                            "Session title generation failed",
                            &options.trace_context,
                            "session_title_generation.failed",
                            &error,
                        );
                        match &options.goal_summary_target_id {
                            Some(target_id) => persist_fallback_goal_summary_title(
                                &runtime,
                                PersistFallbackGoalSummaryTitleInput {
                                    objective: input.clone(),
                                    reason: "session_title_generation_failed".to_string(),
                                    target_id: target_id.clone(),
                                    trace_context: options.trace_context.clone(),
                                },
                            ),
                            None => Ok(()),
                        }
                    }
                };
                model_context.release();
                if let Err(error) = fallback {
                    warn(
                        &runtime,
                        "Session title fallback persistence failed",
                        &options.trace_context,
                        "session_title_generation.fallback_failed",
                        &error,
                    );
                }
            },
        );
        true
    }

    /// `generateAndPersistSessionTitle(input, messageID, traceContext, options = {})`.
    fn generate_and_persist_session_title(
        runtime: &AgentRuntime,
        input: &str,
        message_id: Option<MessageId>,
        trace_context: &TraceContext,
        goal_summary_target_id: Option<String>,
        model_context: Option<TitleModelContext>,
    ) -> Result<(), RuntimeError> {
        let (session_store, session_id, logger) = {
            let internal = runtime.lock();
            (
                internal.session_store.clone(),
                internal.session_id.clone(),
                internal.logger.clone(),
            )
        };
        let initial_session = match &session_store {
            Some(store) => store.get_session(&session_id)?,
            None => None,
        };
        let Some(initial_session) = initial_session else {
            return Ok(());
        };
        if initial_session.parent_id.is_some()
            || initial_session.task_type != SessionTaskType::Interactive
        {
            return Ok(());
        }

        if should_skip_generated_title_for_first_query_edit(
            runtime,
            &initial_session,
            message_id.as_ref(),
            trace_context,
        )? {
            return Ok(());
        }

        let should_persist_session_title =
            initial_session.title_source != Some(SessionTitleSource::Custom);
        if !should_persist_session_title && goal_summary_target_id.is_none() {
            if let Some(logger) = &logger {
                logger.debug(
                    "Session title generation skipped",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "event": "session_title_generation.skipped",
                            "module": "core.runtime",
                            "reason": "custom_title",
                        }),
                    )),
                );
            }
            return Ok(());
        }
        if let Some(target_id) = &goal_summary_target_id
            && let Some(logger) = &logger
        {
            logger.info(
                "Goal summary title generation started",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "goal_summary_title_generation.started",
                        "module": "core.runtime",
                        "querySource": SESSION_TITLE_QUERY_SOURCE,
                        "status": "started",
                        "targetId": target_id,
                    }),
                )),
            );
        }

        let generated = generate_title_candidate(
            runtime,
            input,
            GenerateTitleCandidateOptions {
                message_id: message_id.clone(),
                query_source: SESSION_TITLE_QUERY_SOURCE.to_string(),
                trace_context: trace_context.clone(),
                model_context,
            },
        )?;
        let Some(generated) = generated else {
            if let Some(target_id) = &goal_summary_target_id {
                // The first /goal uses the session title sidecar as the summaryTitle source
                // too; an empty answer must write the target summary's fallback, or the first
                // iteration has no semantic title.
                persist_fallback_goal_summary_title(
                    runtime,
                    PersistFallbackGoalSummaryTitleInput {
                        objective: input.to_string(),
                        reason: "session_title_empty".to_string(),
                        target_id: target_id.clone(),
                        trace_context: trace_context.clone(),
                    },
                )?;
            }
            return Ok(());
        };

        if should_persist_session_title {
            persist_generated_session_title(
                runtime,
                PersistGeneratedSessionTitleInput {
                    message_id: message_id.clone(),
                    model_selection: generated.model_selection.clone(),
                    title: generated.title.clone(),
                    trace_context: generated.trace_context.clone(),
                },
            )?;
        }

        if let Some(target_id) = goal_summary_target_id {
            persist_generated_goal_summary_title(
                runtime,
                PersistGeneratedGoalSummaryTitleInput {
                    target_id,
                    title: generated.title,
                    trace_context: generated.trace_context,
                },
            )?;
        }
        Ok(())
    }
}
