//! Port of `apps/zcode-cli/packages/core/src/tool/executor/telemetry.ts` (30 lines): the agent
//! telemetry span around one tool call.
//!
//! Not ported by rule (PORTING.md section 7, no telemetry): the types stay
//! (`ToolExecutionSpanWriter` of the contracts, `deps.agent_telemetry`), the behaviour does
//! not. The telemetry port is never asked to start a tool span, so the call always takes the
//! original's path for a missing port, `execute(undefined)`: the work runs with no span, and its
//! result or error passes through unchanged (the original's `catch` only finishes the span and
//! rethrows).

use zc_contracts::telemetry::agent_execution::ToolExecutionSpanWriter;

use crate::runtime::types::RuntimeError;
use crate::tool::executor::types::{ToolExecuteOptions, ToolExecutorDeps};
use crate::tool::types::{ExecutableToolCall, ToolExecutionResult};

/// `runToolCallWithTelemetry(deps, toolCall, options, execute)`.
pub fn run_tool_call_with_telemetry<F>(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    options: Option<&ToolExecuteOptions>,
    execute: F,
) -> Result<ToolExecutionResult, RuntimeError>
where
    F: FnOnce(Option<&dyn ToolExecutionSpanWriter>) -> Result<ToolExecutionResult, RuntimeError>,
{
    // `deps.agentTelemetry?.startTool({ registeredToolName, toolCallId })` and the span's
    // cancel/failure finish read these; telemetry is not ported.
    let _ = (deps, tool_call, options);
    execute(None)
}
