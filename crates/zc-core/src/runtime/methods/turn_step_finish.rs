//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-step-finish.ts` (46 lines):
//! the step-finish part and the completed assistant message of a model step that ended in tool
//! calls.

use zc_contracts::interfaces::session_store_port::{
    MessagePart, StepFinishPart, StepFinishPartType,
};
use zc_contracts::interfaces::shared::{MessageId, create_part_id};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::Map;
use zc_rt::{Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::tool_result::to_token_usage_info;
use crate::runtime::internal_turn_methods::AssistantMessageUpdate;
use crate::runtime::methods::message_persistence::{persist_assistant_message, persist_part};
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

/// The options of [`persist_tool_model_step_finish`].
pub struct PersistToolModelStepFinishOptions<'a> {
    /// `assistantCreatedAt`.
    pub assistant_created_at: i64,
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `modelTraceContext`.
    pub model_trace_context: TraceContext,
    /// `result`.
    pub result: &'a RuntimeModelTextResult,
}

/// `persistToolModelStepFinish(runtime, state, options)`. `state.model` is never absent in
/// the port (`Arc<dyn Model>`), so the original's "requires the loop Model" throw cannot occur.
pub fn persist_tool_model_step_finish(
    runtime: &AgentRuntime,
    state: &RegularTurnLoopState,
    options: PersistToolModelStepFinishOptions<'_>,
) -> Result<(), RuntimeError> {
    let model = state.model.clone();
    let session_id = runtime.lock().session_id.clone();
    persist_part(
        runtime,
        &MessagePart::StepFinish(StepFinishPart {
            id: create_part_id(None),
            session_id,
            message_id: options.assistant_message_id.clone(),
            type_: StepFinishPartType::Value,
            reason: options.result.finish_reason.clone(),
            snapshot: None,
            cost: 0.0,
            tokens: to_token_usage_info(Some(&options.result.usage)),
            extra: Map::new(),
        }),
        &options.model_trace_context,
        None,
    )?;
    persist_assistant_message(
        runtime,
        &options.assistant_message_id,
        &state.current_user_message_id,
        options.assistant_created_at,
        Some(AssistantMessageUpdate {
            completed: Some(SystemClock::new().wall_ms()),
            error: None,
            finish: Some(options.result.finish_reason.clone()),
            tokens: Some(to_token_usage_info(Some(&options.result.usage))),
        }),
        &options.model_trace_context,
        Some(&model),
    )
}

// Test of `persist_tool_model_step_finish`: WAITS ON: AgentRuntime::new (over the runtime; the
// original is two pass-through persists with no value of its own to pin beyond the part shape
// above).
