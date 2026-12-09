//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/interaction-auto-resolution.ts`
//! (29 lines): record a phase of the automatic ending of an AskUserQuestion.
//!
//! Differences from the TypeScript: the `input` (`UserInputAutoResolutionUpdatedPayload &
//! { traceContext? }`) is `UserInputAutoResolutionUpdateInput` of `internal_methods.rs`, its
//! payload part in `base`. The original has no test of its own for this file; a test of the
//! appended event waits on `AgentRuntime::new` (lanes/t11/STATUS.md).

use zc_contracts::events::session_events::{
    SessionEventType, UserInputAutoResolutionUpdatedPayload,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::UserInputAutoResolutionUpdateInput;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::RuntimeError;

/// `recordUserInputAutoResolutionUpdate(input)`: the event goes through the runtime's durable
/// append and sink chain, so that the desktop's continuous view and the web's replay restore
/// the same absolute times.
pub fn record_user_input_auto_resolution_update(
    runtime: &AgentRuntime,
    input: UserInputAutoResolutionUpdateInput,
) -> Result<(), RuntimeError> {
    let trace_context = input
        .trace_context
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
    let payload = serde_json::to_value(UserInputAutoResolutionUpdatedPayload {
        interaction_id: input.base.interaction_id,
        tool_call_id: input.base.tool_call_id,
        auto_resolution: input.base.auto_resolution,
    })
    .map_err(|error| RuntimeError::new(error.to_string()))?;
    let event = create_event(
        runtime,
        SessionEventType::UserInputAutoResolutionUpdated,
        payload,
        &trace_context,
    );
    append_event(runtime, event, &trace_context)
}
