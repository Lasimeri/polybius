//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/background-notifications.ts`
//! (246 lines): background task notifications become runtime commands, are sealed for a
//! subagent's child runtime, and are persisted as one synthetic user notice per batch.
//!
//! Mapping: `this` is `runtime: &AgentRuntime` (ruling on R-T5-15); fields are copied out under
//! one lock and the ports called with it released. JavaScript `trim` is the JavaScript
//! whitespace set (`zc_json::number::is_js_whitespace`). The batch is a non-empty slice (the
//! original's tuple type `[T, ...T[]]`); an empty slice answers as the original cannot be
//! called with one: `None`.
//!
//! Compiles: `seal_background_task_notifications`,
//! `should_suppress_task_notification_runtime_command`,
//! `resolve_background_task_notification_origin_meta` (and the private source resolver),
//! `persist_background_task_notification_command`, `persist_background_task_notification_batch`
//! (eleventh run), `enqueue_background_task_notification` (seventeenth run).

use serde_json::json;
use zc_contracts::interfaces::session_store_port::SessionTaskType;
use zc_json::number::is_js_whitespace;
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, BackgroundResultSource as BackgroundSource,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::command_queue::TaskNotificationRuntimeCommand;
use crate::runtime::deps::trace_log_context;
use crate::runtime::types::SealBackgroundTaskNotificationsInput;
use crate::runtime_task::notification_policy::{
    SealedSubagentBashNotificationInput, should_suppress_sealed_subagent_bash_notification,
};

use crate::runtime::command_queue::{
    RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority, TaskNotificationSource,
    create_runtime_command_id,
};

/// `MAX_BACKGROUND_RESULT_TITLES`.
const MAX_BACKGROUND_RESULT_TITLES: usize = 3;

/// The original's `String.prototype.trim`.
fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The inline `notification` parameter of `enqueueBackgroundTaskNotification`.
#[derive(Debug, Clone)]
pub struct BackgroundTaskNotificationInput {
    /// `originMeta`.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// `taskId`.
    pub task_id: Option<String>,
    /// `text`.
    pub text: String,
    /// `toolName`.
    pub tool_name: Option<String>,
    /// `traceContext`.
    pub trace_context: zc_contracts::tracing::tracer::TraceContext,
}

/// `enqueueBackgroundTaskNotification(notification)`.
pub fn enqueue_background_task_notification(
    runtime: &AgentRuntime,
    notification: BackgroundTaskNotificationInput,
) {
    let (shutting_down, registry, current_generation, logger, session_store, session_id) = {
        let guard = runtime.lock();
        (
            guard.shutting_down,
            guard.runtime_task_registry.clone(),
            guard.branch_generation,
            guard.logger.clone(),
            guard.session_store.clone(),
            guard.session_id.clone(),
        )
    };
    if shutting_down {
        // Defends the direct call path: during session teardown only task state may settle;
        // no model turn may start.
        if let Some(logger) = &logger {
            logger.info(
                "Dropped background task notification during runtime shutdown",
                Some(&trace_log_context(
                    &notification.trace_context,
                    json!({
                        "event": "runtime.background_task_notification.shutdown_dropped",
                        "module": "core.runtime",
                        "taskId": notification.task_id,
                        "toolName": notification.tool_name,
                    }),
                )),
            );
        }
        return;
    }
    let task = notification
        .task_id
        .as_deref()
        .filter(|task_id| !task_id.is_empty())
        .and_then(|task_id| registry.get(task_id));
    let branch_generation = task
        .as_ref()
        .and_then(|task| task.branch_generation)
        .unwrap_or(current_generation);
    if branch_generation != current_generation {
        if let Some(logger) = &logger {
            logger.debug(
                "Dropped stale-branch background task notification",
                Some(&trace_log_context(
                    &notification.trace_context,
                    json!({
                        "branchGeneration": branch_generation,
                        "currentBranchGeneration": current_generation,
                        "event": "runtime.background_task_notification.stale_branch_dropped",
                        "module": "core.runtime",
                        "taskId": notification.task_id,
                    }),
                )),
            );
        }
        return;
    }
    let command_id = create_runtime_command_id();
    crate::runtime::methods::runtime_command_queue::enqueue_runtime_command(
        runtime,
        RuntimeCommand::TaskNotification(Box::new(TaskNotificationRuntimeCommand {
            base: RuntimeCommandBase {
                off_peak_execution_id: None,
                created_at: zc_rt::Clock::wall_ms(&zc_rt::SystemClock::new()),
                id: command_id.clone(),
                priority: RuntimeCommandPriority::Next,
                trace_context: notification.trace_context.clone(),
            },
            branch_generation: branch_generation as u64,
            source: TaskNotificationSource::BackgroundTask,
            origin_meta: notification.origin_meta.clone(),
            task_id: notification.task_id.clone(),
            text: notification.text.clone(),
            tool_name: notification.tool_name.clone(),
        })),
    );
    // The wake enters the ledger (admitted): the runtime command queue is memory only, the
    // ledger is the one durable trace; resume settles leftovers as discarded(session_resumed).
    let Some(session_store) = session_store else {
        return;
    };
    // `payload.text` is the struct's field; the other keys keep the original's order.
    let mut payload = serde_json::Map::new();
    if let Some(task_id) = notification.task_id.as_ref().filter(|id| !id.is_empty()) {
        payload.insert("taskId".to_string(), json!(task_id));
    }
    if let Some(origin_meta) = &notification.origin_meta {
        payload.insert("originMeta".to_string(), json!(origin_meta));
    }
    let trace_context = notification.trace_context.clone();
    crate::runtime::methods::residency::track_residency_blocking_work(runtime, move || {
        session_store
            .save_session_input(
                &zc_contracts::interfaces::session_store_port::SaveSessionInputRecordInput {
                    id: command_id,
                    session_id,
                    kind: "backgroundNotification".to_string(),
                    delivery:
                        zc_contracts::interfaces::session_store_port::SessionInputDelivery::Queue,
                    payload: zc_contracts::interfaces::session_store_port::SessionInputPayload {
                        text: notification.text.clone(),
                        extra: payload,
                    },
                },
            )
            .map_err(crate::runtime::types::RuntimeError::from)
    })
    .unwrap_or_else(|error| {
        if let Some(logger) = &logger {
            logger.warn(
                "Failed to admit background notification to ledger",
                Some(&trace_log_context(
                    &trace_context,
                    json!({
                        "errorMessage": error.to_string(),
                        "event": "session_input.admit_failed",
                        "module": "core.runtime",
                        "status": "failed",
                    }),
                )),
            );
        }
    });
}

/// `sealBackgroundTaskNotifications(input)`.
pub fn seal_background_task_notifications(
    runtime: &AgentRuntime,
    input: SealBackgroundTaskNotificationsInput,
) {
    let (trace_context, logger) = {
        let mut guard = runtime.lock();
        if guard.config.task_type != Some(SessionTaskType::SubagentChild) {
            return;
        }
        guard.background_task_notifications_sealed = true;
        guard.background_task_notification_seal_reason = Some(input.reason);
        (
            input
                .trace_context
                .clone()
                .unwrap_or_else(|| guard.root_trace_context.clone()),
            guard.logger.clone(),
        )
    };
    if let Some(logger) = logger {
        logger.info(
            "Subagent runtime background task notifications sealed",
            Some(&trace_log_context(
                &trace_context,
                json!({
                    "event": "runtime.background_task_notifications.sealed",
                    "module": "core.runtime",
                    "reason": input.reason,
                }),
            )),
        );
    }
}

/// `resolveBackgroundTaskNotificationSource(commands)`: present only when the whole batch has
/// one source; a mixed or missing source is not inferred from the representative task.
/// `pub` (private in the original) until its gated caller compiles.
pub fn resolve_background_task_notification_source(
    commands: &[TaskNotificationRuntimeCommand],
) -> Option<BackgroundSource> {
    let source = commands.first()?.origin_meta.as_ref()?.background_source;
    if commands.iter().any(|command| {
        command
            .origin_meta
            .as_ref()
            .map(|meta| meta.background_source)
            != Some(source)
    }) {
        return None;
    }
    Some(source)
}

/// `resolveBackgroundTaskNotificationOriginMeta(commands)`.
pub fn resolve_background_task_notification_origin_meta(
    commands: &[TaskNotificationRuntimeCommand],
) -> Option<BackgroundResultOriginMeta> {
    // One command: its originMeta passes through whole (the workflowNotification payload rides
    // along: the manifest's only data source).
    if commands.len() == 1 {
        return commands[0].origin_meta.clone();
    }

    let mut origin_metas: Vec<&BackgroundResultOriginMeta> = Vec::new();
    for command in commands {
        let origin_meta = command.origin_meta.as_ref()?;
        if js_trim(&origin_meta.work_id).is_empty() || js_trim(&origin_meta.title).is_empty() {
            return None;
        }
        origin_metas.push(origin_meta);
    }

    let representative = *origin_metas.first()?;
    let visible_titles: Vec<&str> = origin_metas
        .iter()
        .take(MAX_BACKGROUND_RESULT_TITLES)
        .map(|origin_meta| js_trim(&origin_meta.title))
        .collect();
    let remaining_count = origin_metas.len() - visible_titles.len();
    let mut parts: Vec<String> = visible_titles
        .iter()
        .map(|title| title.to_string())
        .collect();
    if remaining_count > 0 {
        parts.push(format!("+{remaining_count}"));
    }
    let title = parts.join(" \u{b7} ");

    // A batch reuses the first task's display anchor and only synthesizes the title; the
    // workflowNotification payload is deliberately not synthesized (one turn, one manifest).
    Some(BackgroundResultOriginMeta {
        background_source: representative.background_source,
        work_id: representative.work_id.clone(),
        title,
        workflow_notification: None,
        workflow_blocked: None,
    })
}

/// `PersistedBackgroundTaskNotificationBatch`.
#[derive(Debug, Clone, PartialEq)]
pub struct PersistedBackgroundTaskNotificationBatch {
    /// Present only when the whole batch has one source.
    pub background_source: Option<BackgroundSource>,
    /// `messageId`.
    pub message_id: String,
    /// `originMeta`.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// `text`.
    pub text: String,
}

/// `persistBackgroundTaskNotificationCommand(command)`.
pub fn persist_background_task_notification_command(
    runtime: &AgentRuntime,
    command: TaskNotificationRuntimeCommand,
) -> Result<String, crate::runtime::types::RuntimeError> {
    let persisted = persist_background_task_notification_batch(runtime, &[command], true)?;
    Ok(persisted.message_id)
}

/// `persistBackgroundTaskNotificationBatch(commands, midTurn = false)`: one synthetic message
/// for the whole batch, every ledger identity still settled one by one.
pub fn persist_background_task_notification_batch(
    runtime: &AgentRuntime,
    commands: &[TaskNotificationRuntimeCommand],
    mid_turn: bool,
) -> Result<PersistedBackgroundTaskNotificationBatch, crate::runtime::types::RuntimeError> {
    let first_command = &commands[0];
    let background_source = resolve_background_task_notification_source(commands);
    let origin_meta = resolve_background_task_notification_origin_meta(commands);
    let text = commands
        .iter()
        .map(|command| command.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    crate::runtime::methods::context::ensure_context_initialized(
        runtime,
        &first_command.base.trace_context,
        None,
    )?;
    let message_id = crate::runtime::deps::create_message_id(None);
    let input_presentation = if mid_turn {
        "task_notification_steer"
    } else {
        "task_notification"
    };
    runtime.lock().message_history.add_user(
        zc_contracts::model::index::ModelMessageContent::Text(text.clone()),
        crate::agent::runtime_input_presentation::runtime_input_metadata(&json!(
            input_presentation
        )),
    );
    let mut metadata = serde_json::Map::new();
    metadata.insert("inputPresentation".to_string(), json!(input_presentation));
    if let Some(origin_meta) = &origin_meta {
        metadata.insert("originMeta".to_string(), json!(origin_meta));
    }
    metadata.insert("visibility".to_string(), json!("model-only"));
    // Read before the call: a lock taken inside the argument list would be held through it.
    let notice_session_id = runtime.lock().session_id.clone();
    crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session(
        runtime,
        crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions {
            message_id: message_id.clone(),
            session_id: notice_session_id,
            source: zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource::BackgroundTask,
            text: text.clone(),
            trace_context: first_command.base.trace_context.clone(),
            metadata: Some(metadata),
            visibility: Some(
                zc_contracts::interfaces::session_store_port::MessageVisibility::ModelOnly,
            ),
        },
    )?;
    let (session_store, session_id, logger) = {
        let guard = runtime.lock();
        (
            guard.session_store.clone(),
            guard.session_id.clone(),
            guard.logger.clone(),
        )
    };
    for command in commands {
        let Some(session_store) = &session_store else {
            break;
        };
        if let Err(error) =
            session_store.mark_session_input_promoted(&command.base.id, &session_id, &message_id)
            && let Some(logger) = &logger
        {
            logger.warn(
                "Failed to mark background notification promoted",
                Some(&trace_log_context(
                    &command.base.trace_context,
                    json!({
                        "commandId": command.base.id,
                        "errorMessage": error.to_string(),
                        "event": "session_input.promote_mark_failed",
                        "module": "core.runtime",
                        "status": "failed",
                    }),
                )),
            );
        }
    }
    Ok(PersistedBackgroundTaskNotificationBatch {
        background_source,
        message_id,
        origin_meta,
        text,
    })
}

/// `shouldSuppressTaskNotificationRuntimeCommand(command)`.
pub fn should_suppress_task_notification_runtime_command(
    runtime: &AgentRuntime,
    command: &TaskNotificationRuntimeCommand,
) -> bool {
    let (registry, is_subagent_child_runtime, notification_sealed, seal_reason, logger) = {
        let guard = runtime.lock();
        (
            guard.runtime_task_registry.clone(),
            guard.config.task_type == Some(SessionTaskType::SubagentChild),
            guard.background_task_notifications_sealed,
            guard.background_task_notification_seal_reason,
            guard.logger.clone(),
        )
    };
    let registry_task = command
        .task_id
        .as_deref()
        .filter(|task_id| !task_id.is_empty())
        .and_then(|task_id| registry.get(task_id));
    if !should_suppress_sealed_subagent_bash_notification(SealedSubagentBashNotificationInput {
        is_subagent_child_runtime,
        notification_sealed,
        registry_task: registry_task.as_ref(),
        tool_name: command.tool_name.as_deref(),
    }) {
        return false;
    }

    if let Some(logger) = logger {
        logger.info(
            "Suppressed sealed subagent background Bash notification",
            Some(&trace_log_context(
                &command.base.trace_context,
                json!({
                    "commandId": command.base.id,
                    "event": "runtime.background_task_notification.suppressed",
                    "module": "core.runtime",
                    "reason": seal_reason,
                    "taskId": command.task_id,
                    "toolName": command.tool_name,
                }),
            )),
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::command_queue::{
        RuntimeCommandBase, RuntimeCommandPriority, TaskNotificationSource,
    };
    use zc_contracts::tracing::tracer::create_root_trace_context;

    fn meta(source: BackgroundSource, work_id: &str, title: &str) -> BackgroundResultOriginMeta {
        BackgroundResultOriginMeta {
            background_source: source,
            work_id: work_id.to_string(),
            title: title.to_string(),
            workflow_notification: None,
            workflow_blocked: None,
        }
    }

    fn cmd(origin_meta: Option<BackgroundResultOriginMeta>) -> TaskNotificationRuntimeCommand {
        TaskNotificationRuntimeCommand {
            base: RuntimeCommandBase {
                off_peak_execution_id: None,
                created_at: 0,
                id: "c".to_string(),
                priority: RuntimeCommandPriority::Next,
                trace_context: create_root_trace_context(Default::default()),
            },
            branch_generation: 0,
            source: TaskNotificationSource::BackgroundTask,
            origin_meta,
            task_id: None,
            text: "t".to_string(),
            tool_name: None,
        }
    }

    /// Every row of `lanes/t5/notifications_probe.ts` (origin meta, then source). The single
    /// command passes its meta through whole; a batch keeps only the three base fields.
    #[test]
    fn origin_meta_and_source_follow_the_original() {
        use BackgroundSource::{Bash, Subagent, Workflow};
        type Row = (
            &'static str,
            Vec<TaskNotificationRuntimeCommand>,
            Option<BackgroundResultOriginMeta>,
            Option<BackgroundSource>,
        );
        let rows: Vec<Row> = vec![
            (
                "single",
                vec![cmd(Some(meta(Bash, "w1", " One ")))],
                Some(meta(Bash, "w1", " One ")),
                Some(Bash),
            ),
            ("single-none", vec![cmd(None)], None, None),
            (
                "two",
                vec![
                    cmd(Some(meta(Bash, "w1", " One "))),
                    cmd(Some(meta(Bash, "w2", "Two"))),
                ],
                Some(meta(Bash, "w1", "One \u{b7} Two")),
                Some(Bash),
            ),
            (
                "mixed",
                vec![
                    cmd(Some(meta(Bash, "w1", "One"))),
                    cmd(Some(meta(Subagent, "w2", "Two"))),
                ],
                Some(meta(Bash, "w1", "One \u{b7} Two")),
                None,
            ),
            (
                "five",
                (1..=5)
                    .map(|n| cmd(Some(meta(Workflow, &format!("w{n}"), &format!("T{n}")))))
                    .collect(),
                Some(meta(Workflow, "w1", "T1 \u{b7} T2 \u{b7} T3 \u{b7} +2")),
                Some(Workflow),
            ),
            (
                "blank-title",
                vec![
                    cmd(Some(meta(Bash, "w1", "One"))),
                    cmd(Some(meta(Bash, "w2", "  "))),
                ],
                None,
                Some(Bash),
            ),
            (
                "blank-work",
                vec![
                    cmd(Some(meta(Bash, " ", "One"))),
                    cmd(Some(meta(Bash, "w2", "Two"))),
                ],
                None,
                Some(Bash),
            ),
            (
                "missing",
                vec![cmd(Some(meta(Bash, "w1", "One"))), cmd(None)],
                None,
                None,
            ),
        ];
        for (name, commands, origin_meta, source) in rows {
            assert_eq!(
                resolve_background_task_notification_origin_meta(&commands),
                origin_meta,
                "{name}"
            );
            assert_eq!(
                resolve_background_task_notification_source(&commands),
                source,
                "{name}"
            );
        }
    }
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `notifications.seal.*`).
#[cfg(test)]
mod runtime_tests {
    use zc_contracts::interfaces::session_store_port::SessionTaskType;

    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::{
        AgentRuntimeConfig, BackgroundTaskNotificationSealReason,
        SealBackgroundTaskNotificationsInput,
    };

    fn seal_input() -> SealBackgroundTaskNotificationsInput {
        SealBackgroundTaskNotificationsInput {
            reason: BackgroundTaskNotificationSealReason::SubagentTerminal,
            trace_context: None,
        }
    }

    #[test]
    fn only_a_subagent_child_seals_its_notifications() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        seal_background_task_notifications(&runtime, seal_input());
        {
            let internal = runtime.lock();
            assert!(!internal.background_task_notifications_sealed);
            assert_eq!(internal.background_task_notification_seal_reason, None);
        }
        let child = test_runtime(AgentRuntimeConfig {
            task_type: Some(SessionTaskType::SubagentChild),
            ..AgentRuntimeConfig::default()
        });
        seal_background_task_notifications(&child, seal_input());
        let internal = child.lock();
        assert!(internal.background_task_notifications_sealed);
        assert_eq!(
            internal.background_task_notification_seal_reason,
            Some(BackgroundTaskNotificationSealReason::SubagentTerminal)
        );
    }
}
