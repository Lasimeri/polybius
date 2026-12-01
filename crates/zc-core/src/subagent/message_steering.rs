//! Port of `apps/zcode-cli/packages/core/src/subagent/message-steering.ts`: the message sink a
//! running subagent registers on its registry task, through which the coordinator's SendMessage
//! reaches the subagent's running turn as a `guide` input presented as `coordinator_steer`.
//!
//! A steer the runtime rejects with `no_active_turn` is tried again up to 20 times, 10 ms apart,
//! then once more; any other rejection, and the last one, fail the send with
//! `Subagent message rejected: <reason>` (the runner then queues the message on the task).
//!
//! Differences: the runtime is the [`SteerableRuntime`] trait with its own input type (the
//! contracts' `TurnSteerInput` requires a turn id the original's sink does not send); the wait
//! between attempts blocks the calling thread.
//!
//! Every expected value in the tests is pinned by lanes/t3/message_texts_probe.ts (`sink.*`).

use std::sync::Arc;
use std::time::Duration;

use zc_contracts::errors::index::{CoreError, CoreErrorType, create_core_error};
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::{
    TurnSteerDeliveryMode, TurnSteerRejectReason, TurnSteerResult,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime_task::registry::{
    RuntimeTaskMessageDelivery, RuntimeTaskMessageSink, RuntimeTaskMessageSinkRef,
    RuntimeTaskPendingMessage,
};

/// The attempts after a `no_active_turn` rejection before the last one.
const STEER_RETRIES: usize = 20;

/// The wait between two attempts.
const STEER_RETRY_WAIT: Duration = Duration::from_millis(10);

/// What the sink hands the subagent's runtime (`runtime.steerTurn({...})`).
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentSteerInput {
    /// Always `guide` (inline in the running turn).
    pub delivery: TurnSteerDeliveryMode,
    /// Always `coordinator_steer`.
    pub input_presentation: RuntimeInputPresentation,
    /// The text ([`format_subagent_coordinator_message`]).
    pub input: String,
    /// The message's id.
    pub input_id: String,
    /// The message's trace, else the sink's.
    pub trace_context: TraceContext,
}

/// A runtime whose running turn takes steered input (`SteerableRuntime`).
pub trait SteerableRuntime: Send + Sync {
    /// Hands `input` to the running turn (`steerTurn`).
    fn steer_turn(&self, input: &SubagentSteerInput) -> TurnSteerResult;
}

/// `formatSubagentCoordinatorMessage`: the summary (trimmed with the JavaScript white space set),
/// a blank line and the message; the message alone when the summary is blank or absent.
pub fn format_subagent_coordinator_message(message: &str, summary: Option<&str>) -> String {
    match summary
        .map(|summary| summary.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|summary| !summary.is_empty())
    {
        Some(summary) => format!("{summary}\n\n{message}"),
        None => message.to_string(),
    }
}

/// `"no_active_turn"` and the other reasons as the original prints them.
fn reason_text(reason: TurnSteerRejectReason) -> &'static str {
    match reason {
        TurnSteerRejectReason::NoActiveTurn => "no_active_turn",
        TurnSteerRejectReason::ExpectedTurnMismatch => "expected_turn_mismatch",
        TurnSteerRejectReason::TurnNotSteerable => "turn_not_steerable",
        TurnSteerRejectReason::EmptyInput => "empty_input",
        TurnSteerRejectReason::InputTooLarge => "input_too_large",
    }
}

struct SubagentMessageSink {
    runtime: Arc<dyn SteerableRuntime>,
    trace_context: TraceContext,
}

impl SubagentMessageSink {
    /// `steerSubagentMessage`.
    fn steer(&self, message: &RuntimeTaskPendingMessage) -> TurnSteerResult {
        let input = SubagentSteerInput {
            delivery: TurnSteerDeliveryMode::Guide,
            input_presentation: RuntimeInputPresentation::CoordinatorSteer,
            input: format_subagent_coordinator_message(
                &message.message,
                message.summary.as_deref(),
            ),
            input_id: message.id.clone(),
            trace_context: message
                .trace_context
                .clone()
                .unwrap_or_else(|| self.trace_context.clone()),
        };
        for _ in 0..STEER_RETRIES {
            let result = self.runtime.steer_turn(&input);
            if !matches!(
                result,
                TurnSteerResult::Rejected {
                    reason: TurnSteerRejectReason::NoActiveTurn,
                    ..
                }
            ) {
                return result;
            }
            std::thread::sleep(STEER_RETRY_WAIT);
        }
        self.runtime.steer_turn(&input)
    }
}

impl RuntimeTaskMessageSink for SubagentMessageSink {
    fn send(
        &self,
        message: &RuntimeTaskPendingMessage,
    ) -> Result<RuntimeTaskMessageDelivery, Box<CoreError>> {
        match self.steer(message) {
            TurnSteerResult::Rejected { reason, .. } => Err(Box::new(create_core_error(
                CoreErrorType::UnknownError,
                &format!("Subagent message rejected: {}", reason_text(reason)),
                None,
            ))),
            TurnSteerResult::Queued { .. } => Ok(RuntimeTaskMessageDelivery::Steered),
        }
    }
}

/// `createSubagentMessageSink(runtime, { traceContext })`: a sink that steers every message into
/// `runtime`'s running turn and answers `steered`.
pub fn create_subagent_message_sink(
    runtime: Arc<dyn SteerableRuntime>,
    trace_context: TraceContext,
) -> RuntimeTaskMessageSinkRef {
    RuntimeTaskMessageSinkRef(Arc::new(SubagentMessageSink {
        runtime,
        trace_context,
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Scripted {
        answer: Option<TurnSteerRejectReason>,
        inputs: Mutex<Vec<SubagentSteerInput>>,
    }

    impl SteerableRuntime for Scripted {
        fn steer_turn(&self, input: &SubagentSteerInput) -> TurnSteerResult {
            self.inputs.lock().expect("inputs").push(input.clone());
            match self.answer {
                Some(reason) => TurnSteerResult::Rejected {
                    active_turn_id: None,
                    reason,
                },
                None => TurnSteerResult::Queued {
                    pending_input_id: "p".to_string(),
                    queue_length: 1,
                    turn_id: "turn_1".to_string(),
                },
            }
        }
    }

    fn trace() -> TraceContext {
        TraceContext {
            trace_id: "t".to_string(),
            query_id: None,
            span_id: Some("s".to_string()),
            parent_span_id: None,
            parent_id: None,
            session_id: None,
            turn_id: None,
            attributes: None,
        }
    }

    fn message(id: &str, summary: &str) -> RuntimeTaskPendingMessage {
        RuntimeTaskPendingMessage {
            id: id.to_string(),
            is_meta: None,
            message: "M".to_string(),
            origin: None,
            queued_at: 0,
            summary: Some(summary.to_string()),
            trace_context: None,
        }
    }

    /// lanes/t3/message_texts_probe.ts `sink.no_active_turn.*`, `sink.turn_not_steerable.*`,
    /// `sink.accepted.*`.
    #[test]
    fn the_sink_steers_retries_and_rejects_as_the_original() {
        for (answer, attempts, error) in [
            (
                Some(TurnSteerRejectReason::NoActiveTurn),
                21,
                "Subagent message rejected: no_active_turn",
            ),
            (
                Some(TurnSteerRejectReason::TurnNotSteerable),
                1,
                "Subagent message rejected: turn_not_steerable",
            ),
        ] {
            let runtime = Arc::new(Scripted {
                answer,
                inputs: Mutex::new(Vec::new()),
            });
            let sink = create_subagent_message_sink(runtime.clone(), trace());
            let failure = sink
                .0
                .send(&message("msg_1", "  S  "))
                .expect_err("rejected");
            assert_eq!(failure.message, error);
            let inputs = runtime.inputs.lock().expect("inputs");
            assert_eq!(inputs.len(), attempts);
            assert_eq!(
                inputs[0],
                SubagentSteerInput {
                    delivery: TurnSteerDeliveryMode::Guide,
                    input_presentation: RuntimeInputPresentation::CoordinatorSteer,
                    input: "S\n\nM".to_string(),
                    input_id: "msg_1".to_string(),
                    trace_context: trace(),
                }
            );
        }
        let runtime = Arc::new(Scripted {
            answer: None,
            inputs: Mutex::new(Vec::new()),
        });
        let sink = create_subagent_message_sink(runtime.clone(), trace());
        assert_eq!(
            sink.0.send(&message("msg_2", " ")).ok(),
            Some(RuntimeTaskMessageDelivery::Steered)
        );
        assert_eq!(runtime.inputs.lock().expect("inputs")[0].input, "M");
    }

    #[test]
    fn a_blank_or_missing_summary_leaves_the_message_alone() {
        assert_eq!(format_subagent_coordinator_message("M", None), "M");
        assert_eq!(
            format_subagent_coordinator_message("M", Some("\u{a0} ")),
            "M"
        );
        assert_eq!(
            format_subagent_coordinator_message("M", Some(" Plan ")),
            "Plan\n\nM"
        );
    }
}
