//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/goal-state-reminder.ts` (79
//! lines): the goal state change reminder, deferred while a Stop pauses the goal and aborts
//! the running tools.
//!
//! Differences from the TypeScript:
//! - The original mutates the `activeTurn` object it is handed, which is the runtime's own
//!   `this.activeTurn`. `close_goal_state_change_reminder_deferral` takes the turn's id and
//!   mutates the runtime's `active_turn` when it is that turn (an `ActiveTurnSteeringState` is
//!   owned by the runtime's state, not shared).
//! - `this.messageHistory` is a `Box<dyn MessageHistory>` owned by the runtime's state: the
//!   attachment is added under the lock (one critical section, no await inside).

use serde_json::json;
use zc_contracts::interfaces::session_store_port::MessageVisibility;
use zc_contracts::interfaces::shared::{TurnId, create_message_id};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{SyntheticUserMessageSource, trace_log_context};
use crate::runtime::internal_methods::GoalStateChangeReminderInput;
use crate::runtime::internal_turn_methods::PersistSyntheticUserNoticeForSessionOptions;
use crate::runtime::methods::context::ensure_context_initialized;
use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
use crate::runtime::types::{
    ActiveTurnKind, ActiveTurnSteeringState, PendingGoalStateChangeReminder, RuntimeError,
};
use crate::system_reminder::source::SystemReminderSource;

/// `recordGoalStateChangeReminder(input)`.
pub fn record_goal_state_change_reminder(
    runtime: &AgentRuntime,
    input: GoalStateChangeReminderInput,
) -> Result<(), RuntimeError> {
    let trace_context = {
        let mut internal = runtime.lock();
        let trace_context = input
            .trace_context
            .clone()
            .unwrap_or_else(|| internal.root_trace_context.clone());
        if let Some(active_turn) = internal.active_turn.as_mut()
            && active_turn.kind == ActiveTurnKind::Regular
            && active_turn.goal_state_change_reminder_deferral_open
        {
            // Stop pauses the goal first and then aborts the running tool. Writing history now
            // would put the reminder between the tool_use and the cancelled tool_result, and
            // the next request would break the provider's grammar.
            active_turn.pending_goal_state_change_reminder =
                Some(PendingGoalStateChangeReminder { text: input.text });
            return Ok(());
        }
        trace_context
    };
    materialize_goal_state_change_reminder(runtime, &input.text, &trace_context)
}

/// `openGoalStateChangeReminderDeferral(activeTurn)`.
pub fn open_goal_state_change_reminder_deferral(active_turn: Option<&mut ActiveTurnSteeringState>) {
    if let Some(active_turn) = active_turn
        && active_turn.kind == ActiveTurnKind::Regular
    {
        active_turn.goal_state_change_reminder_deferral_open = true;
    }
}

/// `closeGoalStateChangeReminderDeferral(activeTurn, traceContext)`.
pub fn close_goal_state_change_reminder_deferral(
    runtime: &AgentRuntime,
    active_turn_id: Option<&TurnId>,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (pending, logger) = {
        let mut internal = runtime.lock();
        let logger = internal.logger.clone();
        let Some(active_turn) = internal
            .active_turn
            .as_mut()
            .filter(|turn| Some(&turn.turn_id) == active_turn_id)
        else {
            return Ok(());
        };
        if active_turn.kind != ActiveTurnKind::Regular {
            return Ok(());
        }
        // The active turn lives on until the terminal and accounting work ends, so its
        // presence can no longer decide who owns the pending reminder. Close synchronously
        // first; a reminder that arrives later materializes at once.
        active_turn.goal_state_change_reminder_deferral_open = false;
        let Some(pending) = active_turn.pending_goal_state_change_reminder.take() else {
            return Ok(());
        };
        (pending, logger)
    };

    if let Err(error) =
        materialize_goal_state_change_reminder(runtime, &pending.text, trace_context)
        && let Some(logger) = logger
    {
        // The authoritative target is stored first; a failed reminder persistence must not
        // stop the Stop turn from sending its terminal event. One materialization, no retry,
        // cursor or extra persistence state at the end of the turn.
        logger.warn(
            "Failed to materialize pending goal state reminder",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "target.reminder.materialize.failed",
                    "module": "core.runtime",
                    "status": "failed",
                }),
            )),
        );
    }
    Ok(())
}

/// `materializeGoalStateChangeReminder(text, traceContext)`.
fn materialize_goal_state_change_reminder(
    runtime: &AgentRuntime,
    text: &str,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    ensure_context_initialized(runtime, trace_context, None)?;
    let session_id = {
        let mut internal = runtime.lock();
        internal
            .message_history
            .add_attachment(SystemReminderSource::GoalStateChange, text.to_owned());
        internal.session_id.clone()
    };
    persist_synthetic_user_notice_for_session(
        runtime,
        PersistSyntheticUserNoticeForSessionOptions {
            message_id: create_message_id(None),
            session_id,
            source: SyntheticUserMessageSource::GoalStateChange,
            text: text.to_owned(),
            trace_context: trace_context.clone(),
            metadata: None,
            visibility: Some(MessageVisibility::ModelOnly),
        },
    )
}

#[cfg(test)]
mod tests {
    use zc_contracts::tracing::tracer::TraceContext;

    use super::*;

    fn turn(kind: ActiveTurnKind) -> ActiveTurnSteeringState {
        ActiveTurnSteeringState {
            kind,
            goal_state_change_reminder_deferral_open: false,
            pending_goal_state_change_reminder: None,
            pending_inputs: Vec::new(),
            steerable: true,
            trace_context: TraceContext::new("trace_t11"),
            turn_id: "turn_1".into(),
            input_id: None,
        }
    }

    /// Printed by the original (`lanes/t11/queue_probe.ts`, `openDeferral`): regular true,
    /// compact false, rewind false, undefined no throw.
    #[test]
    fn open_deferral_marks_only_a_regular_turn() {
        let cases = [
            (ActiveTurnKind::Regular, true),
            (ActiveTurnKind::Compact, false),
            (ActiveTurnKind::Rewind, false),
        ];
        for (kind, expected) in cases {
            let mut active_turn = turn(kind);
            open_goal_state_change_reminder_deferral(Some(&mut active_turn));
            assert_eq!(
                active_turn.goal_state_change_reminder_deferral_open,
                expected
            );
        }
        open_goal_state_change_reminder_deferral(None);
    }
}
