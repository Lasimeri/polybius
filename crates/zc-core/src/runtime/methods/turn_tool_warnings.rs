//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-tool-warnings.ts` (82 lines):
//! `handleToolCallAnomalyWarnings`, the tool-call budget and repeated-call warnings of a turn
//! step (a reminder entry for the next request plus a `ModelAnomalyWarning` event).
//!
//! The original passes the runtime explicitly (not `this`); the port keeps that parameter.
//!
//! Differences, each forced by the port:
//! - The original's `RegularTurnLoopState` structurally satisfies the detectors' state type.
//!   Here the detectors take `&mut dyn RepeatedToolCallWarningState`; [`WarningState`] lends
//!   the loop state's three fields to them (a borrowing wrapper, so that lane t11's type needs no
//!   impl of this lane's making).
//! - `toolCalls` are the history's calls (`ToolCallInput`, which carry `modelCallWrapper`), so
//!   `toModelToolCall` has the wrapper to unwrap, as in the original.

use serde_json::json;
use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::model::index::ModelToolCall;
use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::message_history::{
    RuntimeMessageEntry, ToolCallInput, system_reminder_attachment_entry, to_model_tool_call,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::model_anomaly::{
    RepeatedToolCallWarningState, build_repeated_tool_call_reminder_body,
    build_tool_call_budget_reminder_body, detect_repeated_tool_call_warnings,
    detect_tool_call_budget_warning,
};
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
use crate::runtime::methods::turn_output_token_continuation::on_runtime::commit_turn_request_entries;
use crate::runtime::types::RuntimeError;
use crate::system_reminder::source::SystemReminderSource;

/// The `options` parameter of `handleToolCallAnomalyWarnings`.
pub struct HandleToolCallAnomalyWarningsOptions<'a> {
    /// `modelTraceContext`.
    pub model_trace_context: &'a TraceContext,
    /// `toolCalls`.
    pub tool_calls: &'a [ToolCallInput],
}

/// The loop state as the detectors' state: its three warning fields.
struct WarningState<'a>(&'a mut RegularTurnLoopState);

impl RepeatedToolCallWarningState for WarningState<'_> {
    fn anomaly_warnings_injected(&mut self) -> &mut i64 {
        &mut self.0.anomaly_warnings_injected
    }

    fn repeated_tool_call_signature(&mut self) -> &mut Option<String> {
        &mut self.0.repeated_tool_call_signature
    }

    fn repeated_tool_call_streak_count(&mut self) -> &mut i64 {
        &mut self.0.repeated_tool_call_streak_count
    }
}

/// `handleToolCallAnomalyWarnings(runtime, state, options)`.
pub fn handle_tool_call_anomaly_warnings(
    runtime: &AgentRuntime,
    state: &mut RegularTurnLoopState,
    options: HandleToolCallAnomalyWarningsOptions<'_>,
) -> Result<(), RuntimeError> {
    let guard = runtime.lock().config.model_anomaly_guard;
    let budget_warning = detect_tool_call_budget_warning(
        state.tool_call_count,
        options.tool_calls.len() as i64,
        &mut WarningState(state),
        guard.as_ref(),
    );
    if let Some(budget_warning) = budget_warning {
        if budget_warning.warning_injected {
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(
                        SystemReminderSource::ModelAnomaly,
                        build_tool_call_budget_reminder_body(budget_warning.observed_count),
                    ),
                )],
            );
        }
        let warning_event = create_event(
            runtime,
            SessionEventType::ModelAnomalyWarning,
            json!({
                "category": "tool_call_budget",
                "severity": "warning",
                "observedCount": budget_warning.observed_count,
                "threshold": budget_warning.threshold,
                "warningInjected": budget_warning.warning_injected,
            }),
            options.model_trace_context,
        );
        append_event(runtime, warning_event.clone(), options.model_trace_context)?;
        state.events.push(warning_event);
    }

    let model_tool_calls: Vec<ModelToolCall> =
        options.tool_calls.iter().map(to_model_tool_call).collect();
    let repeated_warnings = detect_repeated_tool_call_warnings(
        &model_tool_calls,
        &mut WarningState(state),
        guard.as_ref(),
    );
    for warning in repeated_warnings {
        if warning.warning_injected {
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(
                        SystemReminderSource::ModelAnomaly,
                        build_repeated_tool_call_reminder_body(
                            &warning.tool_name,
                            warning.observed_count,
                        ),
                    ),
                )],
            );
        }
        let warning_event = create_event(
            runtime,
            SessionEventType::ModelAnomalyWarning,
            json!({
                "category": "repeated_tool_call",
                "severity": "warning",
                "observedCount": warning.observed_count,
                "threshold": warning.threshold,
                "toolCallId": warning.tool_call_id,
                "toolName": warning.tool_name,
                "warningInjected": warning.warning_injected,
            }),
            options.model_trace_context,
        );
        append_event(runtime, warning_event.clone(), options.model_trace_context)?;
        state.events.push(warning_event);
    }
    Ok(())
}
