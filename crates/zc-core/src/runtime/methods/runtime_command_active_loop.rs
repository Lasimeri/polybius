//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-command-active-loop.ts`
//! (90 lines): an active turn takes the queued background notifications and subagent replies
//! into its own loop.
//!
//! Differences from the TypeScript:
//! - `ActiveLoopRuntimeCommandDrainResult` is declared once, in `runtime/internal_methods.rs`
//!   as `DrainedActiveLoopRuntimeCommands` (the trait method's return type); this file uses it.
//! - GATED AS ONE STATEMENT (ruling R-T10-12): the `SubagentMessage` arm, WAITS ON
//!   `crate::runtime::methods::subagent_messages::on_runtime::persist_subagent_message_command`
//!   (lane t12, gated in its file's `mod on_runtime`; checked 2026-12-08, fifth run). While it
//!   is absent a live companion statement (marked WHILE GATED, removed with the gate) leaves a
//!   subagent reply in the queue for the outer drain instead of consuming it mid-turn.

mod waiting {
    use serde_json::Value;

    use zc_contracts::model::index::ModelMessageContent;

    use crate::agent::message_history::{RuntimeMessageEntry, create_runtime_user_entry};
    use crate::agent::runtime_input_presentation::runtime_input_metadata;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::command_queue::{RuntimeCommand, RuntimeCommandPriority};
    use crate::runtime::internal_methods::DrainedActiveLoopRuntimeCommands;
    use crate::runtime::methods::background_notifications::{
        persist_background_task_notification_command,
        should_suppress_task_notification_runtime_command,
    };
    use crate::runtime::methods::runtime_command_generation::is_stale_branch_runtime_command;
    #[cfg(any())] // WAITS ON: persist_subagent_message_command (lane t12), see the arm below.
    use crate::runtime::methods::subagent_messages::on_runtime::persist_subagent_message_command;
    use crate::runtime::types::RuntimeError;
    use zc_shared::zcode_protocol_v4::workflow_row_meta::BackgroundResultSource;

    /// `drainPendingRuntimeCommandsForActiveLoop()`.
    pub fn drain_pending_runtime_commands_for_active_loop(
        runtime: &AgentRuntime,
    ) -> Result<DrainedActiveLoopRuntimeCommands, RuntimeError> {
        let commands = runtime
            .lock()
            .runtime_command_queue
            .get_by_max_priority(RuntimeCommandPriority::Next);
        let mut consumed_command_ids = Vec::new();
        let mut background_subagent_result_consumed = false;
        let mut workflow_result_consumed = false;
        let mut message_ids = Vec::new();
        let mut runtime_entries = Vec::new();

        for command in commands {
            // A queued controlOnly turn (the settings turn of the GUI "configure") does not
            // enter the active turn, and the notifications enqueued after it must not be
            // taken here first: they speak of the new run it just recorded, and the model
            // must read "the settings changed, the new run is X" before the new run's
            // progress. Stop here; the rest is left to the outer queue in order.
            if matches!(command, RuntimeCommand::ControlOnlyTurn(_)) {
                break;
            }
            if !matches!(
                command,
                RuntimeCommand::TaskNotification(_) | RuntimeCommand::SubagentMessage(_)
            ) {
                continue;
            }
            // WHILE GATED (R-T10-12): the `SubagentMessage` arm below WAITS ON
            // subagent_messages::on_runtime::persist_subagent_message_command; until it lands a
            // subagent reply is not removed here and stays queued for the outer drain. This
            // statement goes with the gate.
            if matches!(command, RuntimeCommand::SubagentMessage(_)) {
                continue;
            }
            let removed = runtime
                .lock()
                .runtime_command_queue
                .remove_by_id(command.id());
            let Some(removed) = removed else {
                continue;
            };
            if is_stale_branch_runtime_command(runtime, &removed) {
                continue;
            }

            let (message_id, text, steer) = match &removed {
                RuntimeCommand::TaskNotification(notification) => {
                    if should_suppress_task_notification_runtime_command(runtime, notification) {
                        continue;
                    }
                    let message_id = persist_background_task_notification_command(
                        runtime,
                        (**notification).clone(),
                    )?;
                    (
                        message_id,
                        notification.text.clone(),
                        "task_notification_steer",
                    )
                }
                // WAITS ON: crate::runtime::methods::subagent_messages::on_runtime::
                // persist_subagent_message_command (lane t12). Absent: a subagent reply never
                // reaches this match (the companion statement above leaves it queued).
                #[cfg(any())]
                RuntimeCommand::SubagentMessage(message) => {
                    let message_id = persist_subagent_message_command(runtime, message, true)?;
                    (message_id, message.text.clone(), "subagent_reply_steer")
                }
                _ => continue,
            };

            consumed_command_ids.push(removed.id().clone());
            // The active loop creates no new TurnStarted; the consumed fact is carried into
            // the terminal state of the current turn, and only a structured subagent source
            // counts, so that a Bash task does not mix in.
            if let RuntimeCommand::TaskNotification(notification) = &removed {
                let source = notification
                    .origin_meta
                    .as_ref()
                    .map(|meta| meta.background_source);
                if source == Some(BackgroundResultSource::Subagent) {
                    background_subagent_result_consumed = true;
                }
                if source == Some(BackgroundResultSource::Workflow) {
                    workflow_result_consumed = true;
                }
            }
            message_ids.push(message_id);
            runtime_entries.push(RuntimeMessageEntry::Message(create_runtime_user_entry(
                ModelMessageContent::Text(text),
                runtime_input_metadata(&Value::String(steer.to_owned())).as_ref(),
            )));
        }

        Ok(DrainedActiveLoopRuntimeCommands {
            background_subagent_result_consumed,
            workflow_result_consumed,
            drained: consumed_command_ids.len(),
            consumed_command_ids,
            message_ids,
            runtime_entries,
        })
    }
}
pub use waiting::*;
