//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-track.ts` (45 lines).
//!
//! Takes a **resumed** dwf run back into background tracking. The submit path is tracked by the
//! tool executor when CreateWorkflow returns backgrounded; a resume is a v4 command with no tool
//! call in flight, so four things would go undone: the runtime-task registry entry (the session
//! reclaim guard), BackgroundTaskStarted, the polling and terminal waiter, and the settlement
//! notification. This method builds a tool descriptor and goes through the executor's same
//! trackBackgroundTask.
//!
//! The descriptor: `id` is the **original toolCallId** (restored from dwf_run.tool_call_id); an
//! old run without one gets a synthetic `resume-` prefixed id. `name` is always CreateWorkflow.
//! `input.name` feeds the display-name fallback chain. The turn id is absent on purpose: a resume
//! comes from a UI command and belongs to no model turn.

use serde_json::{Map, Value, json};
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::dynamic_workflow_activation::{
    ActivateDynamicWorkflowToolsInput, DynamicWorkflowActivationSource,
    activate_dynamic_workflow_tools,
};
use crate::runtime::types::RuntimeError;
use crate::tool::types::ExecutableToolCall;

/// The input of [`track_resumed_dynamic_workflow_run`].
#[derive(Debug, Clone, Default)]
pub struct TrackResumedDynamicWorkflowRunInput {
    /// `runId`.
    pub run_id: String,
    /// `toolCallId?`.
    pub tool_call_id: Option<String>,
    /// `name?`.
    pub name: Option<String>,
    /// `traceContext?`.
    pub trace_context: Option<TraceContext>,
}

/// `trackResumedDynamicWorkflowRun(input)`.
pub fn track_resumed_dynamic_workflow_run(
    runtime: &AgentRuntime,
    input: TrackResumedDynamicWorkflowRunInput,
) -> Result<(), RuntimeError> {
    let (executor, root_trace_context) = {
        let guard = runtime.lock();
        (guard.executor.clone(), guard.root_trace_context.clone())
    };
    let trace_context = input.trace_context.unwrap_or(root_trace_context);
    let tool_call = ExecutableToolCall {
        model_call_wrapper: None,
        id: input
            .tool_call_id
            .unwrap_or_else(|| format!("resume-{}", input.run_id)),
        name: CREATE_WORKFLOW_TOOL_NAME.to_string(),
        input: match input.name {
            None => json!({}),
            Some(name) => json!({ "name": name }),
        },
    };
    let mut output = Map::new();
    output.insert(
        "backgroundTaskId".to_string(),
        Value::String(input.run_id.clone()),
    );
    output.insert(
        "status".to_string(),
        Value::String("backgrounded".to_string()),
    );
    // The constructor sets the executor before the runtime is handed out (`config.rs`
    // `get_tool_executor`); an absent one is an error here, never a panic.
    let executor = executor
        .ok_or_else(|| RuntimeError::new("trackResumedDynamicWorkflowRun: no tool executor"))?;
    executor.track_external_background_task(&tool_call, &output, &trace_context, None)?;
    // A successful GUI Resume activates the tool surface: the run's terminal notification makes
    // the model call GetWorkflowRun, and without that tool it would be stuck.
    activate_dynamic_workflow_tools(
        runtime,
        ActivateDynamicWorkflowToolsInput {
            source: DynamicWorkflowActivationSource::RunControl,
            trace_context: Some(trace_context),
        },
    );
    Ok(())
}
