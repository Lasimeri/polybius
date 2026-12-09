//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/cancelled-stream-persistence.ts`
//! (54 lines): flushes the text and reasoning a cancelled model stream already delivered.

use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::types::RuntimeModelStreamSnapshot;

/// The options of `persist_cancelled_stream_snapshot`.
pub struct PersistCancelledStreamSnapshotOptions<'a> {
    /// `assistantCreatedAt`.
    pub assistant_created_at: i64,
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `snapshot`.
    pub snapshot: &'a RuntimeModelStreamSnapshot,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `persistCancelledStreamSnapshot(runtime, options)`.
pub fn persist_cancelled_stream_snapshot(
    runtime: &crate::runtime::agent_runtime::AgentRuntime,
    options: PersistCancelledStreamSnapshotOptions<'_>,
) -> Result<(), crate::runtime::types::RuntimeError> {
    use zc_contracts::interfaces::session_store_port::{
        MessagePart, ReasoningPart, ReasoningPartType, StartEndTime, TextPart, TextPartType,
    };
    use zc_contracts::interfaces::shared::create_part_id;
    use zc_json::value::Map;
    use zc_rt::{Clock, SystemClock};

    use crate::runtime::methods::message_persistence::persist_part;
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::has_assistant_reasoning_content;

    // When the user stops, the model request exits with an error and the final text /
    // reasoning persistence of the success path never runs; only the text and reasoning that
    // already reached this process are flushed here, tools wait for the terminal path.
    let completed_at = SystemClock::new().wall_ms();
    let session_id = runtime.lock().session_id.clone();
    for reasoning in &options.snapshot.reasoning {
        if !has_assistant_reasoning_content(reasoning) {
            continue;
        }
        persist_part(
            runtime,
            &MessagePart::Reasoning(ReasoningPart {
                id: create_part_id(None),
                session_id: session_id.clone(),
                message_id: options.assistant_message_id.clone(),
                type_: ReasoningPartType::Value,
                text: reasoning.text.clone(),
                metadata: reasoning.provider_options.clone(),
                time: StartEndTime {
                    start: options.assistant_created_at,
                    end: Some(completed_at),
                },
                extra: Map::new(),
            }),
            &options.trace_context,
            None,
        )?;
    }
    if options.snapshot.text.is_empty() {
        return Ok(());
    }
    persist_part(
        runtime,
        &MessagePart::Text(TextPart {
            id: create_part_id(None),
            session_id,
            message_id: options.assistant_message_id.clone(),
            type_: TextPartType::Value,
            text: options.snapshot.text.clone(),
            synthetic: None,
            ignored: None,
            time: Some(StartEndTime {
                start: options.assistant_created_at,
                end: Some(completed_at),
            }),
            metadata: None,
            extra: Map::new(),
        }),
        &options.trace_context,
        None,
    )
}
