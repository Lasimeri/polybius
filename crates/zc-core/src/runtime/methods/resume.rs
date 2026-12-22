//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/resume.ts` (465 lines).
//!
//! The whole file is ported (eighteenth run: `resumeFromStore`, `syncPersistedSessionTitleForResume`,
//! `hasRestoredTitleEvent`, `extractPersistedEnvInfo`).
//!
//! Mapping: `this` is `runtime: &AgentRuntime` (ruling on R-T5-15); the store and logger are
//! copied out under the lock and called with it released; the original's `try/catch` that logs
//! and answers `null` is the `Err` arm that logs and answers `Ok(None)`. A log field the
//! original leaves `undefined` is left out of the log context (`defined`).

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::hooks::index::HookEventName;
use zc_contracts::interfaces::context_source_port::EnvInfo;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, SESSION_ENTRY_EXECUTION_STATE, SessionInfo,
    SessionStoreOptionalMethod, SessionTitleSource, ToolState,
};
use zc_contracts::logging::logger::LogContext;
use zc_contracts::tools::target::{SessionGoal, format_goal_state_for_model};
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::execution_state::{
    ExecutionState, ExecutionStateInput, execution_state_schema, resolve_execution_state,
};

use crate::agent::message_history::MessageHistoryImpl;
use crate::agent::read_file_state_hydrator::HistoricalToolPart;
use crate::agent::session_history_hydrator::{
    ActiveSessionMessagesOptions, HydrateMessageHistoryFromSessionInput, active_session_messages,
    hydrate_message_history_from_session,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{hydrate_read_file_state_from_session, trace_log_context};
use crate::runtime::helpers::conversation::{
    GetLatestActiveSessionMessageIdOptions, get_latest_active_session_message_id,
};
use crate::runtime::helpers::permission_grant_resume::restore_permission_grant_marker;
use crate::runtime::helpers::persisted_remote_session_path_repair::{
    RepairPersistedRemoteSessionPathsOptions, repair_persisted_remote_session_paths,
};
use crate::runtime::helpers::project_memory_recall::reset_project_memory_recall;
use crate::runtime::internal_hook_methods::SessionStartHookSource;
use crate::runtime::methods::compact_persistence::recover_interrupted_compact_timelines;
use crate::runtime::methods::context::ensure_context_initialized;
use crate::runtime::methods::dynamic_workflow_activation::restore_dynamic_workflow_activation_on_resume;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::hooks::{
    inject_hook_additional_context_into_message_history, run_session_start_hooks,
};
use crate::runtime::methods::session_shell_environment::{
    AnnounceSessionShellEnvironmentNoticeAfterResumeOptions,
    RestoreSessionShellEnvironmentSelectionForResumeOptions,
    announce_session_shell_environment_notice_after_resume, get_session_shell_selection,
    restore_session_shell_environment_selection_for_resume,
};
use crate::runtime::methods::steering::discard_persisted_pending_steer_inputs;
use crate::runtime::methods::turn_model_step_usage::main_turn_cache_hit_aggregate_from_messages;
use crate::runtime::methods::workspace_checkpoint_persistence::{
    restore_workspace_checkpoint_entries, restore_workspace_file_rewind_entries,
};
use crate::runtime::types::{
    AgentRuntimeConfig, ResumeSessionOptions, ResumeSessionResult, RuntimeError,
};
use crate::system_reminder::source::SystemReminderSource;

/// `toScheduleState(schedule)`: the turn state's view of a tool schedule; each item keeps
/// `toolCallId`, `dependencies` and `canRunParallel` only. The original reads nothing of `this`.
pub fn to_schedule_state(
    runtime: &AgentRuntime,
    schedule: &crate::tool::scheduler::ToolSchedule,
) -> crate::agent::turn_state::ToolScheduleState {
    let _ = runtime;
    crate::agent::turn_state::ToolScheduleState {
        items: schedule
            .items
            .iter()
            .map(|item| crate::agent::turn_state::ToolScheduleItem {
                tool_call_id: item.tool_call_id.clone(),
                dependencies: item.dependencies.clone(),
                can_run_parallel: item.can_run_parallel,
            })
            .collect(),
        parallel_groups: schedule.parallel_groups.clone(),
        execution_order: schedule.execution_order.clone(),
    }
}

/// The log context of the original's object literal: a field the original leaves `undefined`
/// (here `null`) is not written.
fn defined(trace_context: &TraceContext, fields: Value) -> LogContext {
    let fields = match fields {
        Value::Object(map) => {
            Value::Object(map.into_iter().filter(|(_, v)| !v.is_null()).collect())
        }
        other => other,
    };
    trace_log_context(trace_context, fields)
}

/// `Object.assign(this.config, state)` for an `ExecutionState`.
fn assign_execution_state(config: &mut AgentRuntimeConfig, state: ExecutionState) {
    config.mode = Some(
        serde_json::from_value::<CollaborationMode>(json!(state.mode.as_str()))
            .expect("every execution permission mode is a collaboration mode"),
    );
    config.plan_enabled = Some(state.plan_enabled);
}

/// `resumeFromStore(options?)`.
pub fn resume_from_store(
    runtime: &AgentRuntime,
    options: Option<ResumeSessionOptions>,
) -> Result<ResumeSessionResult, RuntimeError> {
    let (session_store, session_id, root_trace_context, logger) = {
        let guard = runtime.lock();
        (
            guard.session_store.clone(),
            guard.session_id.clone(),
            guard.root_trace_context.clone(),
            guard.logger.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return Err(RuntimeError::from(create_core_error(
            CoreErrorType::ConfigurationError,
            "Cannot resume session without a session store",
            Some(CreateCoreErrorOptions {
                recoverable: Some(false),
                ..Default::default()
            }),
        )));
    };

    let trace_context = options
        .as_ref()
        .and_then(|options| options.trace_context.clone())
        .unwrap_or(root_trace_context);
    let persisted_session = session_store.get_session(&session_id)?;
    // Deletion is the CLI soft delete (time_deleted); archiving belongs to the host, so a
    // soft-deleted session is refused.
    let persisted_session = match persisted_session {
        Some(session) if session.time.deleted.is_none() => session,
        _ => {
            let mut context = Map::new();
            context.insert("sessionId".to_string(), json!(session_id));
            return Err(RuntimeError::from(create_core_error(
                CoreErrorType::SessionNotFound,
                &format!("Session not found: {session_id}"),
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..Default::default()
                }),
            )));
        }
    };
    let on_persistence_failure = |error: &PortError| {
        if let Some(logger) = &logger {
            logger.warn(
                "Session path repair persistence failed; using in-memory repair",
                Some(&trace_log_context(
                    &trace_context,
                    json!({
                        "errorMessage": error.to_string(),
                        "event": "session.path_repair.persist_failed",
                        "module": "core.runtime",
                        "sessionId": session_id,
                    }),
                )),
            );
        }
    };
    let session = repair_persisted_remote_session_paths(
        &*session_store,
        persisted_session,
        RepairPersistedRemoteSessionPathsOptions {
            on_persistence_failure: Some(&on_persistence_failure),
        },
    )
    .map_err(|error| RuntimeError::from(*error))?;

    let mut messages = match options
        .as_ref()
        .and_then(|options| options.persisted_messages.clone())
    {
        Some(messages) => messages,
        None => session_store.messages(&session_id)?,
    };
    let revert = session.revert.as_ref();
    let rewind_target_message_id = revert.and_then(|revert| revert.target_message_id.clone());
    let rewind_created_message_id = revert.and_then(|revert| revert.created_message_id.clone());
    let rewind_kept_message_ids = revert.and_then(|revert| revert.kept_message_ids.clone());
    let branch_cut_after_message_id =
        revert.and_then(|revert| revert.branch_cut_after_message_id.clone());
    let (runtime_task_registry, branch_generation) = {
        let mut guard = runtime.lock();
        guard.branch_generation = revert
            .and_then(|revert| revert.branch_generation)
            .unwrap_or(0);
        (guard.runtime_task_registry.clone(), guard.branch_generation)
    };
    runtime_task_registry.set_active_branch_generation(branch_generation);
    if messages.is_empty()
        && let Some(logger) = &logger
    {
        logger.warn(
            "Session resume loaded zero persisted messages",
            Some(&defined(
                &trace_context,
                json!({
                    "directory": session.directory,
                    "event": "session.resume.persisted_messages_zero",
                    "module": "core.runtime",
                    "rewindCreatedMessageId": rewind_created_message_id,
                    "rewindKeptMessageCount": rewind_kept_message_ids.as_ref().map_or(0, Vec::len),
                    "rewindTargetMessageId": rewind_target_message_id,
                    "sessionId": session_id,
                }),
            )),
        );
    }
    let persisted_env_info = extract_persisted_env_info(&messages);
    if let Some(persisted_env_info) = &persisted_env_info {
        runtime.lock().config.env_info = Some(persisted_env_info.clone());
    }
    let shell_restore = restore_session_shell_environment_selection_for_resume(
        runtime,
        RestoreSessionShellEnvironmentSelectionForResumeOptions {
            current_selection: get_session_shell_selection(runtime),
            trace_context: trace_context.clone(),
        },
    )?;

    {
        let mut guard = runtime.lock();
        guard.working_directory = session.directory.clone();
        guard.config.task_type = Some(session.task_type);
        if let Some(memory) = &mut guard.config.memory {
            // The memory root uses the workspace identity the session was saved with, never the
            // process's start workspace.
            memory.workspace_identity = session.workspace_id.as_ref().map(ToString::to_string);
        }
    }
    reset_project_memory_recall(runtime);
    let (read_file_state, branch_options) = {
        let mut guard = runtime.lock();
        guard.message_history = Box::new(MessageHistoryImpl::new());
        guard.context_builder = None;
        guard.context_initialized = false;
        guard.last_emitted_local_date = None;
        (
            guard.read_file_state.clone(),
            ActiveSessionMessagesOptions {
                branch_cut_after_message_id: branch_cut_after_message_id.clone(),
                include_compact_preserved_segment: None,
                rewind_created_message_id: rewind_created_message_id.clone(),
                rewind_kept_message_ids: rewind_kept_message_ids.clone(),
                rewind_target_message_id: rewind_target_message_id.clone(),
            },
        )
    };
    // A cold resume's history hydration clears the runtime-local read state first; it must run
    // before the context is initialized so that the MEMORY.md state loaded once afterwards
    // matches what the provider sees. `hydrateReadFileStateFromSession`: the port's hydrator
    // takes the tool parts of the active assistant messages (compact-preserved segment
    // excluded), oldest first (the mapping of methods/rewind_message.rs).
    let read_file_state_hydration = {
        let read_state_messages = active_session_messages(
            &messages,
            &ActiveSessionMessagesOptions {
                include_compact_preserved_segment: Some(false),
                ..branch_options.clone()
            },
        );
        type OwnedToolPart = (String, String, bool, Value, Option<Value>);
        let owned_parts: Vec<Vec<OwnedToolPart>> = read_state_messages
            .iter()
            .filter(|message| matches!(message.info, MessageInfo::Assistant(_)))
            .map(|message| {
                message
                    .parts
                    .iter()
                    .filter_map(|part| match part {
                        MessagePart::Tool(tool) => Some(match &tool.state {
                            ToolState::Completed(state) => (
                                tool.id.to_string(),
                                tool.tool.clone(),
                                true,
                                Value::Object(state.input.clone()),
                                Some(Value::Object(state.metadata.clone())),
                            ),
                            _ => (
                                tool.id.to_string(),
                                tool.tool.clone(),
                                false,
                                Value::Null,
                                None,
                            ),
                        }),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let historical: Vec<Vec<HistoricalToolPart<'_>>> = owned_parts
            .iter()
            .map(|parts| {
                parts
                    .iter()
                    .map(
                        |(id, tool, completed, input, metadata)| HistoricalToolPart {
                            id,
                            tool,
                            completed: *completed,
                            input,
                            metadata: metadata.as_ref(),
                        },
                    )
                    .collect()
            })
            .collect();
        hydrate_read_file_state_from_session(
            &historical,
            &mut read_file_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    };
    ensure_context_initialized(runtime, &trace_context, None)?;
    let recovered_compact_timeline_count =
        recover_interrupted_compact_timelines(runtime, &mut messages, &trace_context)?;
    // The history is moved out of the state while it is filled (no lock across the hydrator's
    // artifact reads) and put back before anything else reads it.
    let (mut history, artifact_store) = {
        let mut guard = runtime.lock();
        (
            std::mem::replace(
                &mut guard.message_history,
                Box::new(MessageHistoryImpl::new()),
            ),
            guard.artifact_store.clone(),
        )
    };
    let hydration = hydrate_message_history_from_session(HydrateMessageHistoryFromSessionInput {
        logger: logger.as_ref(),
        artifact_store: artifact_store.as_deref(),
        branch_cut_after_message_id: branch_cut_after_message_id.clone(),
        history: &mut *history,
        messages: &messages,
        rewind_created_message_id: rewind_created_message_id.clone(),
        rewind_kept_message_ids: rewind_kept_message_ids.clone(),
        rewind_target_message_id: rewind_target_message_id.clone(),
    });
    runtime.lock().message_history = history;
    announce_session_shell_environment_notice_after_resume(
        runtime,
        AnnounceSessionShellEnvironmentNoticeAfterResumeOptions {
            persisted_env_info: persisted_env_info.as_ref(),
            restore: &shell_restore,
        },
    );
    let active_messages = active_session_messages(&messages, &branch_options);
    // The compact-preserved segment puts pre-compact messages back into the provider context,
    // but it is not the latest anchor of the post-compact timeline and never a compact parentID.
    let timeline_active_messages = active_session_messages(
        &messages,
        &ActiveSessionMessagesOptions {
            include_compact_preserved_segment: Some(false),
            ..branch_options.clone()
        },
    );
    let latest_assistant = timeline_active_messages
        .iter()
        .rev()
        .find_map(|message| match &message.info {
            MessageInfo::Assistant(info) => Some(info),
            MessageInfo::User(_) => None,
        });
    {
        let latest_conversation_message_id = get_latest_active_session_message_id(
            &timeline_active_messages,
            &GetLatestActiveSessionMessageIdOptions::default(),
        );
        let mut guard = runtime.lock();
        guard.latest_conversation_message_id = latest_conversation_message_id;
        guard.latest_assistant_message_id = latest_assistant.map(|info| info.id.clone());
        guard.latest_assistant_turn_id = latest_assistant.and_then(|info| {
            info.anchor
                .as_ref()
                .and_then(|anchor| anchor.turn_id.clone())
        });
        guard.last_assistant_completed_at_ms =
            latest_assistant.and_then(|info| info.time.completed);
    }

    restore_workspace_checkpoint_entries(runtime, &trace_context)?;
    restore_workspace_file_rewind_entries(runtime, &trace_context)?;
    let event_store = runtime.lock().event_store.clone();
    let restored_events = event_store.get_events(&session_id)?;
    let restored_mode_events: Vec<SessionEvent> = restored_events
        .iter()
        .filter(|event| {
            event.type_ == SessionEventType::SessionCreated
                || event.type_ == SessionEventType::SessionModeChanged
        })
        .cloned()
        .collect();
    let restored_mode = if restored_mode_events.is_empty() {
        None
    } else {
        let guard = runtime.lock();
        Some(
            guard
                .event_reducer
                .reduce(&restored_mode_events)
                .map_err(|error| RuntimeError::new(error.to_string()))?
                .mode,
        )
    };
    let resolved_mode = options
        .as_ref()
        .and_then(|options| options.mode_override)
        .or(restored_mode)
        .or_else(|| {
            session
                .permission
                .as_ref()
                .and_then(|permission| permission.mode)
        });
    if let Some(resolved_mode) = resolved_mode {
        // A cold resume first restores local events (checkpoint, rewind) into the new in-memory
        // event store; they carry no mode, so only authoritative mode events restore the
        // historical value; this invocation's explicit or default mode still wins.
        let state = resolve_execution_state(
            &ExecutionStateInput {
                mode: Some(resolved_mode.as_str().to_string()),
                plan_enabled: None,
            },
            None,
        );
        assign_execution_state(&mut runtime.lock().config, state);
    }
    // The session's own new record wins over the project preference; old records are read for
    // compatibility only, never backfilled.
    let execution_entries = if session_store.implements(SessionStoreOptionalMethod::SessionEntries)
    {
        Some(session_store.session_entries(&session_id, Some(SESSION_ENTRY_EXECUTION_STATE))?)
    } else {
        None
    };
    let saved_execution = execution_state_schema().safe_parse_opt(
        execution_entries
            .as_ref()
            .and_then(|entries| entries.last())
            .map(|entry| &entry.data),
    );
    if saved_execution.success
        && options
            .as_ref()
            .and_then(|options| options.mode_override)
            .is_none()
        && let Some(state) = saved_execution
            .data
            .and_then(|data| serde_json::from_value::<ExecutionState>(data).ok())
    {
        assign_execution_state(&mut runtime.lock().config, state);
    }
    // A resumed child session once kept its persisted execution state: after the parent moved
    // from yolo to build, the child still ran commands without approval. The caller's complete
    // execution state is applied last, over the historical mode and the persisted state.
    if let Some(state) = options
        .as_ref()
        .and_then(|options| options.execution_state_override)
    {
        assign_execution_state(&mut runtime.lock().config, state);
    }
    // An onDemand session's tool surface is restored from the record before the first turn.
    restore_dynamic_workflow_activation_on_resume(runtime, &messages)?;

    restore_permission_grant_marker(runtime, &trace_context)?;

    {
        let aggregate = main_turn_cache_hit_aggregate_from_messages(&active_messages, &messages);
        let turn_number = active_messages
            .iter()
            .filter(|message| match &message.info {
                MessageInfo::User(info) => info.summary.is_none(),
                MessageInfo::Assistant(_) => false,
            })
            .count() as i64;
        let mut guard = runtime.lock();
        guard.main_turn_cache_hit_aggregate = aggregate;
        guard.turn_number = turn_number;
        guard.session_persisted = true;
    }
    sync_persisted_session_title_for_resume(runtime, &restored_events, &session, &trace_context)?;
    discard_persisted_pending_steer_inputs(runtime, &trace_context)?;
    let recovered_steer_input_count = 0;
    let resumed_todos = read_session_todos_for_context(runtime, &trace_context)?;
    let resumed_target = read_session_target_for_context(runtime, &trace_context)?;
    inject_target_state_into_message_history(runtime, resumed_target.as_ref());
    let resumed_target_status = resumed_target
        .as_ref()
        .map(|target| serde_json::to_value(target.status).unwrap_or(Value::Null));

    let mut resumed_payload = json!({
        "directory": session.directory,
        "interruptedToolCount": hydration.interrupted_tool_count,
        "messageCount": hydration.message_count,
        "partCount": hydration.part_count,
        "recoveredCompactTimelineCount": recovered_compact_timeline_count,
        "recoveredSteerInputCount": recovered_steer_input_count,
        "resumedTodoCount": resumed_todos.len(),
    });
    if let Some(status) = &resumed_target_status {
        resumed_payload["resumedTarget"] = status.clone();
    }
    let resumed_event = create_event(
        runtime,
        SessionEventType::SessionResumed,
        resumed_payload,
        &trace_context,
    );
    append_event(runtime, resumed_event, &trace_context)?;
    let session_start_hook_result = run_session_start_hooks(
        runtime,
        SessionStartHookSource::Resume,
        &trace_context,
        options
            .as_ref()
            .and_then(|options| options.abort_signal.as_ref()),
        None,
    )?;
    inject_hook_additional_context_into_message_history(
        runtime,
        HookEventName::SessionStart,
        &session_start_hook_result.additional_contexts,
    );

    if !messages.is_empty()
        && active_messages.is_empty()
        && let Some(logger) = &logger
    {
        logger.warn(
            "Session resume produced zero active messages",
            Some(&defined(
                &trace_context,
                json!({
                    "activeMessageCount": active_messages.len(),
                    "appliedMessageCount": hydration.applied_message_count,
                    "directory": session.directory,
                    "event": "session.resume.active_messages_zero",
                    "hydrationMessageCount": hydration.message_count,
                    "module": "core.runtime",
                    "persistedMessageCount": messages.len(),
                    "recoveredCompactTimelineCount": recovered_compact_timeline_count,
                    "rewindCreatedMessageId": rewind_created_message_id,
                    "rewindKeptMessageCount": rewind_kept_message_ids.as_ref().map_or(0, Vec::len),
                    "sessionId": session_id,
                    "rewindTargetMessageId": rewind_target_message_id,
                }),
            )),
        );
    }
    if !active_messages.is_empty()
        && hydration.applied_message_count == 0
        && let Some(logger) = &logger
    {
        logger.warn(
            "Session resume applied zero history messages",
            Some(&defined(
                &trace_context,
                json!({
                    "activeMessageCount": active_messages.len(),
                    "directory": session.directory,
                    "event": "session.resume.applied_messages_zero",
                    "hydrationMessageCount": hydration.message_count,
                    "module": "core.runtime",
                    "persistedMessageCount": messages.len(),
                    "recoveredCompactTimelineCount": recovered_compact_timeline_count,
                    "rewindCreatedMessageId": rewind_created_message_id,
                    "rewindKeptMessageCount": rewind_kept_message_ids.as_ref().map_or(0, Vec::len),
                    "rewindTargetMessageId": rewind_target_message_id,
                    "sessionId": session_id,
                }),
            )),
        );
    }

    if let Some(logger) = &logger {
        logger.info(
            "Session resumed",
            Some(&defined(
                &trace_context,
                json!({
                    "appliedMessageCount": hydration.applied_message_count,
                    "directory": session.directory,
                    "event": "session.resumed",
                    "interruptedToolCount": hydration.interrupted_tool_count,
                    "messageCount": hydration.message_count,
                    "module": "core.runtime",
                    "partCount": hydration.part_count,
                    "readFileStateRestoredCount": read_file_state_hydration.restored_count,
                    "readFileStateSkippedRangeReadCount": read_file_state_hydration.skipped_range_read_count,
                    "readFileStateSkippedUnreadableEditCount": read_file_state_hydration.skipped_unreadable_edit_count,
                    "recoveredCompactTimelineCount": recovered_compact_timeline_count,
                    "resumedTodoCount": resumed_todos.len(),
                    "resumedTargetStatus": resumed_target_status,
                    "sessionId": session_id,
                    "status": "completed",
                }),
            )),
        );
    }

    Ok(ResumeSessionResult {
        base: hydration,
        directory: session.directory.clone(),
        model_selection: None,
        // An interrupted-compact recovery writes timeline parts back; bootstrap must not hand
        // the pre-recovery messages on, or the first frame revives started/retrying states.
        persisted_messages_reload_required: recovered_compact_timeline_count > 0,
        read_file_state_restored_count: read_file_state_hydration.restored_count,
        read_file_state_skipped_range_read_count: read_file_state_hydration
            .skipped_range_read_count,
        read_file_state_skipped_unreadable_edit_count: read_file_state_hydration
            .skipped_unreadable_edit_count,
        trace_id: trace_context.trace_id.clone(),
    })
}

/// `syncPersistedSessionTitleForResume({ restoredEvents, session, traceContext })`.
fn sync_persisted_session_title_for_resume(
    runtime: &AgentRuntime,
    restored_events: &[SessionEvent],
    session: &SessionInfo,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let title = session.title.trim();
    if title.is_empty() {
        return Ok(());
    }
    let source = session
        .title_source
        .unwrap_or(SessionTitleSource::Generated);
    if has_restored_title_event(restored_events, title, source) {
        return Ok(());
    }

    // A fork child's title is already in the session store when it is created, but copying the
    // history does not copy the parent's SessionTitleUpdated event; the live projection reads
    // only the event stream and would otherwise show the list title as a new task.
    let event = create_event(
        runtime,
        SessionEventType::SessionTitleUpdated,
        json!({
            "previousTitle": "",
            "source": source.as_str(),
            "title": title,
        }),
        trace_context,
    );
    append_event(runtime, event, trace_context)
}

/// `hasRestoredTitleEvent(events, title, source)`.
fn has_restored_title_event(
    events: &[SessionEvent],
    title: &str,
    source: SessionTitleSource,
) -> bool {
    events.iter().any(|event| {
        if event.type_ != SessionEventType::SessionTitleUpdated {
            return false;
        }
        event.payload.get("title").and_then(Value::as_str) == Some(title)
            && event.payload.get("source").and_then(Value::as_str) == Some(source.as_str())
    })
}

/// `extractPersistedEnvInfo(messages)`: the env info of the first user message that has one.
fn extract_persisted_env_info(messages: &[MessageWithParts]) -> Option<EnvInfo> {
    for message in messages {
        let MessageInfo::User(info) = &message.info else {
            continue;
        };

        if let Some(env_info) = info
            .context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.env_info.as_ref())
        {
            return Some(env_info.clone());
        }
    }

    None
}

/// `readSessionTodosForContext(traceContext)`: todo state is continuity context. If the store
/// cannot read it, resume and compact still proceed from transcript history while the
/// degradation is surfaced in structured logs.
pub fn read_session_todos_for_context(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Vec<TodoItem>, RuntimeError> {
    let (session_store, session_id, logger) = {
        let guard = runtime.lock();
        (
            guard.session_store.clone(),
            guard.session_id.clone(),
            guard.logger.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return Ok(Vec::new());
    };
    match session_store.read_todos(&session_id) {
        Ok(todos) => Ok(todos),
        Err(error) => {
            if let Some(logger) = logger {
                logger.warn(
                    "Failed to read session todos for context",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "errorMessage": error.to_string(),
                            "event": "todo.context.read.failed",
                            "module": "core.runtime",
                            "status": "failed",
                        }),
                    )),
                );
            }
            Ok(Vec::new())
        }
    }
}

/// `readSessionTargetForContext(traceContext)`: goal state is continuity context; resume still
/// works from transcript history if goal storage is temporarily unavailable.
pub fn read_session_target_for_context(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<SessionGoal>, RuntimeError> {
    let (session_store, session_id, logger) = {
        let guard = runtime.lock();
        (
            guard.session_store.clone(),
            guard.session_id.clone(),
            guard.logger.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return Ok(None);
    };
    match session_store.read_target(&session_id) {
        Ok(goal) => Ok(goal),
        Err(error) => {
            if let Some(logger) = logger {
                logger.warn(
                    "Failed to read session goal for context",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "errorMessage": error.to_string(),
                            "event": "target.context.read.failed",
                            "module": "core.runtime",
                            "status": "failed",
                        }),
                    )),
                );
            }
            Ok(None)
        }
    }
}

/// `injectTargetStateIntoMessageHistory`: the restored goal as a `resume_goal_state`
/// attachment; nothing when the formatter answers the empty string.
pub fn inject_target_state_into_message_history(
    runtime: &AgentRuntime,
    target: Option<&SessionGoal>,
) {
    let target_state = format_goal_state_for_model(target);
    if target_state.is_empty() {
        return;
    }

    runtime.lock().message_history.add_attachment(
        SystemReminderSource::ResumeGoalState,
        [
            "The current session goal state was restored from session storage.",
            target_state.as_str(),
            "Use it as the authoritative long-running objective unless a later GoalRead result or runtime goal event updates it.",
            "Do not mark the goal complete unless real evidence shows the objective has been achieved.",
            "A completed plan, todo list, checklist, or planning phase is not completion evidence unless the objective was only to produce that artifact.",
        ]
        .join("\n"),
    );
}

/// Tests over a constructed runtime, values from `lanes/t5/runtime_tests_probe.ts` (row
/// `resume.read_session_todos.no_store`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::types::AgentRuntimeConfig;

    /// Pinned by `lanes/t5/schedule_state_probe.ts` (run 2026-12-08).
    #[test]
    fn the_schedule_state_keeps_three_item_fields() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let schedule: crate::tool::scheduler::ToolSchedule = serde_json::from_str(
            r#"{"items":[{"toolCallId":"a","toolName":"Read","dependencies":[],"canRunParallel":true,"readOnly":true},{"toolCallId":"b","toolName":"Edit","dependencies":["a"],"canRunParallel":false,"destructive":true}],"parallelGroups":[["a"],["b"]],"executionOrder":["a","b"]}"#,
        )
        .expect("schedule");
        assert_eq!(
            serde_json::to_string(&to_schedule_state(&runtime, &schedule)).expect("json"),
            r#"{"items":[{"toolCallId":"a","dependencies":[],"canRunParallel":true},{"toolCallId":"b","dependencies":["a"],"canRunParallel":false}],"parallelGroups":[["a"],["b"]],"executionOrder":["a","b"]}"#
        );
    }

    /// Pinned by `lanes/t5/inject_target_state_probe.ts` (run 2026-12-09): no goal adds
    /// nothing (count 0), a goal adds one `resume_goal_state` attachment.
    #[test]
    fn the_target_state_becomes_one_attachment() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let count = || runtime.lock().message_history.get_message_count();
        assert_eq!(count(), 0);
        inject_target_state_into_message_history(&runtime, None);
        assert_eq!(count(), 0);
        let goal: SessionGoal = serde_json::from_str(
            r#"{"targetID":"target_1","sessionID":"sess_00000000-0000-4000-8000-000000000001","objective":"Ship the probe","status":"active","tokenBudget":50000,"tokensUsed":1200,"timeUsedSeconds":90,"time":{"created":1700000000000,"updated":1700000000000}}"#,
        )
        .expect("the probe's goal parses");
        inject_target_state_into_message_history(&runtime, Some(&goal));
        assert_eq!(count(), 1);
        let entries = runtime.lock().message_history.to_runtime_entries();
        assert_eq!(
            serde_json::to_string(entries.last().expect("one entry")).expect("json"),
            r#"{"kind":"attachment","content":"The current session goal state was restored from session storage.\nCurrent session goal state (authoritative):\nStatus: active\nTokens used: 1200\nToken budget: 50000\nTime used: 90 seconds\nObjective (user-provided):\n<untrusted_objective>\nShip the probe\n</untrusted_objective>\nUse it as the authoritative long-running objective unless a later GoalRead result or runtime goal event updates it.\nDo not mark the goal complete unless real evidence shows the objective has been achieved.\nA completed plan, todo list, checklist, or planning phase is not completion evidence unless the objective was only to produce that artifact.","metadata":{"source":"resume_goal_state"}}"#
        );
    }

    /// The probe's session: user `hello`, assistant `hi there`, optionally a completed range Read.
    const USER: &str = r#"{"id":"msg_u1","sessionID":"sess_00000000-0000-4000-8000-000000000001","role":"user","time":{"created":1000},"agent":"build"}"#;
    const USER_TEXT: &str = r#"{"id":"prt_u1","sessionID":"sess_00000000-0000-4000-8000-000000000001","messageID":"msg_u1","type":"text","text":"hello"}"#;
    const ASSISTANT: &str = r#"{"id":"msg_a1","sessionID":"sess_00000000-0000-4000-8000-000000000001","role":"assistant","time":{"created":1001,"completed":1002},"parentID":"msg_u1","mode":"build","agent":"build","path":{"cwd":"/work/probe","root":"/work/probe"},"cost":0,"tokens":{"input":1,"output":2,"reasoning":0,"cache":{"read":0,"write":0}}}"#;
    const ASSISTANT_TEXT: &str = r#"{"id":"prt_a1","sessionID":"sess_00000000-0000-4000-8000-000000000001","messageID":"msg_a1","type":"text","text":"hi there"}"#;
    const TOOL_PART: &str = r#"{"id":"prt_a2","sessionID":"sess_00000000-0000-4000-8000-000000000001","messageID":"msg_a1","type":"tool","callID":"call_1","tool":"Read","state":{"status":"completed","input":{"file_path":"/work/probe/a.txt","offset":5,"limit":1},"output":"line","title":"a.txt","metadata":{},"time":{"start":1001,"end":1002}}}"#;

    /// What one resume leaves, in the probe's printed forms.
    #[derive(Debug)]
    struct Resumed {
        result: String,
        entry_count: usize,
        entries: String,
        state: String,
        events: String,
    }

    /// `run(label, store)` of `lanes/t5/resume_from_store_probe.ts`: a store with the session
    /// (title `t`, directory `/work/probe`) and the given messages and parts, a fresh runtime
    /// (working directory `/work/start`) resumed from it.
    fn resume_case(
        with_session_entries: bool,
        create: bool,
        messages: &[&str],
        parts: &[&str],
    ) -> Result<Resumed, RuntimeError> {
        use crate::runtime::agent_runtime::test_session_store::RecordingSessionStore;
        use crate::runtime::agent_runtime::test_support::{test_deps, test_runtime_with};
        use crate::runtime::types::AgentRuntimeDeps;
        use zc_contracts::interfaces::session_store_port::{CreateSessionInput, MessageInfo};

        let (_, port) = if with_session_entries {
            RecordingSessionStore::new_port_with_session_entries()
        } else {
            RecordingSessionStore::new_port()
        };
        if create {
            let input: CreateSessionInput = serde_json::from_value(json!({
                "id": "sess_00000000-0000-4000-8000-000000000001", "projectID": "p", "slug": "s",
                "directory": "/work/probe", "title": "t", "version": "1", "time": { "created": 5 },
            }))
            .expect("the probe's create input parses");
            port.create_session(&input).expect("creates");
        }
        for message in messages {
            let info: MessageInfo = serde_json::from_str(message).expect("a message parses");
            port.save_message(&info, None).expect("saves");
        }
        for part in parts {
            let part: MessagePart = serde_json::from_str(part).expect("a part parses");
            port.save_part(&part, None).expect("saves");
        }
        let runtime = test_runtime_with(
            AgentRuntimeConfig {
                working_directory: Some("/work/start".to_string()),
                ..AgentRuntimeConfig::default()
            },
            AgentRuntimeDeps {
                session_store: Some(port),
                ..test_deps()
            },
        );
        let options = ResumeSessionOptions {
            trace_context: Some(test_trace()),
            ..ResumeSessionOptions::default()
        };
        let result = resume_from_store(&runtime, Some(options))?;
        let result_json = json!({
            "appliedMessageCount": result.applied_message_count,
            "interruptedToolCount": result.interrupted_tool_count,
            "messageCount": result.message_count,
            "partCount": result.part_count,
            "directory": result.directory,
            "persistedMessagesReloadRequired": result.persisted_messages_reload_required,
            "readFileStateRestoredCount": result.read_file_state_restored_count,
            "readFileStateSkippedRangeReadCount": result.read_file_state_skipped_range_read_count,
            "readFileStateSkippedUnreadableEditCount": result.read_file_state_skipped_unreadable_edit_count,
            "traceId": result.trace_id,
        });
        let entries = runtime.lock().message_history.to_runtime_entries();
        let entry_values: Vec<Value> = entries
            .iter()
            .map(|entry| serde_json::to_value(entry).expect("json"))
            .filter(|entry| entry.pointer("/message/role") != Some(&json!("system")))
            .collect();
        let state = {
            let guard = runtime.lock();
            json!({
                "workingDirectory": guard.working_directory,
                "turnNumber": guard.turn_number,
                "latestConversationMessageId": guard.latest_conversation_message_id,
                "latestAssistantMessageId": guard.latest_assistant_message_id,
                "lastAssistantCompletedAtMs": guard.last_assistant_completed_at_ms,
                "sessionPersisted": guard.session_persisted,
                "branchGeneration": guard.branch_generation,
                "mode": guard.config.mode,
                "planEnabled": guard.config.plan_enabled,
                "taskType": guard.config.task_type,
            })
        };
        let state = match state {
            Value::Object(map) => {
                Value::Object(map.into_iter().filter(|(_, v)| !v.is_null()).collect())
            }
            other => other,
        };
        let session_id = runtime.lock().session_id.clone();
        let event_store = runtime.lock().event_store.clone();
        let events: Vec<Value> = event_store
            .get_events(&session_id)
            .expect("events")
            .iter()
            .map(|event| json!([event.type_, event.payload]))
            .collect();
        Ok(Resumed {
            result: result_json.to_string(),
            entry_count: entries.len(),
            entries: Value::Array(entry_values).to_string(),
            state: state.to_string(),
            events: Value::Array(events).to_string(),
        })
    }

    const USER_ENTRY: &str =
        r#"{"message":{"role":"user","content":"hello"},"metadata":{"source":"real_user"}}"#;
    const EVENTS_TWO_MESSAGES: &str = r#"[["session_title_updated",{"previousTitle":"","source":"generated","title":"t"}],["session_resumed",{"directory":"/work/probe","interruptedToolCount":0,"messageCount":2,"partCount":2,"recoveredCompactTimelineCount":0,"recoveredSteerInputCount":0,"resumedTodoCount":0}]]"#;
    const STATE_ONE_TURN: &str = r#"{"workingDirectory":"/work/probe","turnNumber":1,"latestConversationMessageId":"msg_a1","latestAssistantMessageId":"msg_a1","lastAssistantCompletedAtMs":1002,"sessionPersisted":true,"branchGeneration":0,"mode":"build","planEnabled":false,"taskType":"interactive"}"#;

    /// Pinned by `lanes/t5/resume_from_store_probe.ts` (run 2026-12-09), case `plain`.
    #[test]
    fn resume_restores_one_user_and_one_assistant_message() {
        let resumed = resume_case(true, true, &[USER, ASSISTANT], &[USER_TEXT, ASSISTANT_TEXT])
            .expect("resumes");
        assert_eq!(
            resumed.result,
            r#"{"appliedMessageCount":2,"interruptedToolCount":0,"messageCount":2,"partCount":2,"directory":"/work/probe","persistedMessagesReloadRequired":false,"readFileStateRestoredCount":0,"readFileStateSkippedRangeReadCount":0,"readFileStateSkippedUnreadableEditCount":0,"traceId":"trace-1"}"#
        );
        assert_eq!(resumed.entry_count, 5);
        assert_eq!(
            resumed.entries,
            format!(
                r#"[{USER_ENTRY},{{"message":{{"role":"assistant","content":"hi there","toolCalls":[]}},"tokens":{{"input":1,"output":2,"reasoning":0,"cache":{{"read":0,"write":0}}}}}}]"#
            )
        );
        assert_eq!(resumed.state, STATE_ONE_TURN);
        assert_eq!(resumed.events, EVENTS_TWO_MESSAGES);
    }

    /// Pinned by `lanes/t5/resume_from_store_probe.ts` (run 2026-12-09), case `tool`: the range
    /// Read is skipped by the read-state hydration and becomes a tool result entry.
    #[test]
    fn resume_restores_a_tool_call_and_its_result() {
        let resumed = resume_case(
            true,
            true,
            &[USER, ASSISTANT],
            &[USER_TEXT, ASSISTANT_TEXT, TOOL_PART],
        )
        .expect("resumes");
        assert_eq!(
            resumed.result,
            r#"{"appliedMessageCount":2,"interruptedToolCount":0,"messageCount":2,"partCount":3,"directory":"/work/probe","persistedMessagesReloadRequired":false,"readFileStateRestoredCount":0,"readFileStateSkippedRangeReadCount":1,"readFileStateSkippedUnreadableEditCount":0,"traceId":"trace-1"}"#
        );
        assert_eq!(resumed.entry_count, 6);
        assert_eq!(
            resumed.entries,
            format!(
                r#"[{USER_ENTRY},{{"message":{{"role":"assistant","content":"hi there","toolCalls":[{{"id":"call_1","name":"Read","input":{{"file_path":"/work/probe/a.txt","offset":5,"limit":1}}}}]}},"tokens":{{"input":1,"output":2,"reasoning":0,"cache":{{"read":0,"write":0}}}}}},{{"message":{{"role":"tool","content":"line","toolCallId":"call_1","toolName":"Read","isError":false}}}}]"#
            )
        );
        assert_eq!(resumed.state, STATE_ONE_TURN);
        assert_eq!(
            resumed.events,
            EVENTS_TWO_MESSAGES.replace(r#""partCount":2"#, r#""partCount":3"#)
        );
    }

    /// Pinned by `lanes/t5/resume_from_store_probe.ts` (run 2026-12-09), case `empty`.
    #[test]
    fn resume_of_an_empty_session_restores_nothing() {
        let resumed = resume_case(true, true, &[], &[]).expect("resumes");
        assert_eq!(
            resumed.result,
            r#"{"appliedMessageCount":0,"interruptedToolCount":0,"messageCount":0,"partCount":0,"directory":"/work/probe","persistedMessagesReloadRequired":false,"readFileStateRestoredCount":0,"readFileStateSkippedRangeReadCount":0,"readFileStateSkippedUnreadableEditCount":0,"traceId":"trace-1"}"#
        );
        assert_eq!(resumed.entry_count, 3);
        assert_eq!(resumed.entries, "[]");
        assert_eq!(
            resumed.state,
            r#"{"workingDirectory":"/work/probe","turnNumber":0,"sessionPersisted":true,"branchGeneration":0,"mode":"build","planEnabled":false,"taskType":"interactive"}"#
        );
        assert_eq!(
            resumed.events,
            r#"[["session_title_updated",{"previousTitle":"","source":"generated","title":"t"}],["session_resumed",{"directory":"/work/probe","interruptedToolCount":0,"messageCount":0,"partCount":0,"recoveredCompactTimelineCount":0,"recoveredSteerInputCount":0,"resumedTodoCount":0}]]"#
        );
    }

    /// Pinned by `lanes/t5/resume_from_store_probe.ts` (run 2026-12-09), case `nooptional`: the
    /// store without `sessionEntries` / `saveSessionEntry` resumes as the plain case.
    #[test]
    fn resume_from_a_store_without_the_optional_methods() {
        let resumed = resume_case(
            false,
            true,
            &[USER, ASSISTANT],
            &[USER_TEXT, ASSISTANT_TEXT],
        )
        .expect("resumes");
        assert_eq!(
            resumed.result,
            r#"{"appliedMessageCount":2,"interruptedToolCount":0,"messageCount":2,"partCount":2,"directory":"/work/probe","persistedMessagesReloadRequired":false,"readFileStateRestoredCount":0,"readFileStateSkippedRangeReadCount":0,"readFileStateSkippedUnreadableEditCount":0,"traceId":"trace-1"}"#
        );
        assert_eq!(resumed.entry_count, 5);
        assert_eq!(resumed.state, STATE_ONE_TURN);
        assert_eq!(resumed.events, EVENTS_TWO_MESSAGES);
    }

    /// Pinned by `lanes/t5/resume_from_store_probe.ts` (run 2026-12-09), cases `nostore` and
    /// `unknown`.
    #[test]
    fn resume_without_a_store_or_a_session_fails() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let error = resume_from_store(&runtime, None).expect_err("no store fails");
        assert_eq!(
            error.to_string(),
            "Cannot resume session without a session store"
        );
        let error = resume_case(true, false, &[], &[]).expect_err("an unknown session fails");
        assert_eq!(
            error.to_string(),
            "Session not found: sess_00000000-0000-4000-8000-000000000001"
        );
    }

    #[test]
    fn todos_without_a_session_store_are_empty() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert_eq!(
            read_session_todos_for_context(&runtime, &test_trace()).expect("answers"),
            Vec::<TodoItem>::new()
        );
    }
}

#[cfg(test)]
mod reopen_tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::model::index::{ModelId, ModelProtocolError, ModelProviderId};
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        Model, ModelEvent, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties,
        ModelRequest, ModelResult,
    };
    use zc_rt::CancelToken;

    use super::*;
    use crate::runtime::agent_runtime::test_session_store::RecordingSessionStore;
    use crate::runtime::agent_runtime::test_support::{
        TestRuntimeModel, test_deps, test_runtime_with,
    };
    use crate::runtime::methods::turn::execute_turn;
    use crate::runtime::types::{ModelStreamingMode, TitleGenerationConfig};

    /// Every request's non-system messages as `role: text` (text blocks joined by ` | `).
    type Requests = Arc<Mutex<Vec<Vec<String>>>>;

    /// The fixture's model whose stream answers `answer` and records each request.
    struct AnsweringModel {
        base: Box<dyn Model>,
        answer: String,
        requests: Requests,
    }

    struct Events(std::vec::IntoIter<ModelEvent>);

    impl ModelEventStream for Events {
        fn next(
            &mut self,
            _cancel: &CancelToken,
        ) -> Result<Option<ModelEvent>, ModelProtocolError> {
            Ok(self.0.next())
        }
    }

    impl Model for AnsweringModel {
        fn provider_id(&self) -> &ModelProviderId {
            self.base.provider_id()
        }
        fn model_id(&self) -> &ModelId {
            self.base.model_id()
        }
        fn properties(&self) -> &ModelProperties {
            self.base.properties()
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            self.base.option_specs()
        }
        fn options(&self) -> &ModelOptions {
            self.base.options()
        }
        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
            Box::new(AnsweringModel {
                base: self.base.bind(options),
                answer: self.answer.clone(),
                requests: Arc::clone(&self.requests),
            })
        }
        fn generate_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            self.base.generate_text(request, invocation)
        }
        fn stream_text(
            &self,
            request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            let rows = request
                .messages
                .iter()
                .map(|message| serde_json::to_value(message).expect("serializes"))
                .filter(|message| message["role"] != json!("system"))
                .map(|message| {
                    let text = match &message["content"] {
                        Value::String(text) => text.clone(),
                        Value::Array(blocks) => blocks
                            .iter()
                            .map(|block| block["text"].as_str().unwrap_or("").to_string())
                            .collect::<Vec<_>>()
                            .join(" | "),
                        _ => String::new(),
                    };
                    format!("{}: {}", message["role"].as_str().unwrap_or(""), text)
                })
                .collect();
            self.requests
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(rows);
            let events: Vec<ModelEvent> = [
                json!({ "type": "text_start", "id": "txt" }),
                json!({ "type": "text_delta", "id": "txt", "text": self.answer }),
                json!({ "type": "text_end", "id": "txt" }),
                json!({ "type": "finish", "finishReason": "stop",
                        "usage": { "inputTokens": 11, "outputTokens": 5 } }),
            ]
            .into_iter()
            .map(|event| serde_json::from_value(event).expect("an event parses"))
            .collect();
            Ok(Box::new(Events(events.into_iter())))
        }
    }

    fn runtime_on(
        port: Arc<dyn zc_contracts::interfaces::session_store_port::SessionStorePort>,
        answer: &str,
        requests: &Requests,
    ) -> Arc<AgentRuntime> {
        let mut deps = test_deps();
        deps.session_store = Some(port);
        let answer = answer.to_string();
        let requests = Arc::clone(requests);
        deps.model_factory = Arc::new(move |input| {
            Ok(Arc::new(AnsweringModel {
                base: Box::new(TestRuntimeModel::new(&input.selection)),
                answer: answer.clone(),
                requests: Arc::clone(&requests),
            }) as Arc<dyn Model>)
        });
        test_runtime_with(
            AgentRuntimeConfig {
                title_generation: Some(TitleGenerationConfig {
                    enabled: Some(false),
                    ..Default::default()
                }),
                model_streaming: Some(ModelStreamingMode::On),
                ..Default::default()
            },
            deps,
        )
    }

    /// The request after a reopen, first 60 characters per message.
    fn reopened_request() -> (Vec<String>, Vec<String>) {
        let (_store, port) = RecordingSessionStore::new_port();
        let requests: Requests = Arc::new(Mutex::new(Vec::new()));
        let one = runtime_on(port.clone(), "First answer.", &requests);
        execute_turn(&one, "First prompt.", None, None).expect("turn 1");
        drop(one);
        let two = runtime_on(port, "Second answer.", &requests);
        resume_from_store(&two, None).expect("resumes");
        execute_turn(&two, "Second prompt.", None, None).expect("turn 2");
        let requests = requests.lock().unwrap().clone();
        let cut = |rows: &Vec<String>| -> Vec<String> {
            rows.iter()
                .map(|row| row.chars().take(60).collect())
                .collect()
        };
        (cut(&requests[0]), cut(&requests[1]))
    }

    /// R-T18-8. Expected rows printed by the original's runtime on its own fixture
    /// (lanes/t5/reopen_fixture_probe.ts: recording store, `resumeFromStore` on a second
    /// runtime): turn 1's agent listing reminder comes back in front of the restored prompt.
    /// The assistant row appears three times because the recording store keeps every
    /// `savePart` call (both stores do the same).
    #[test]
    fn the_request_after_a_reopen_carries_turn_ones_listing_as_the_original() {
        let listing = "user: <system-reminder>\nAvailable agent types for the Agent ";
        let (one, two) = reopened_request();
        assert_eq!(one, [listing, "user: First prompt."]);
        assert_eq!(
            two,
            [
                listing,
                "user: First prompt.",
                "assistant: First answer.",
                "assistant: First answer.",
                "assistant: First answer.",
                "user: Second prompt.",
            ]
        );
    }
}
