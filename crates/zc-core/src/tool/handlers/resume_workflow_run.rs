//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/resume-workflow-run.ts` (240 lines).
//!
//! ResumeWorkflowRun: continues a `stopped` dynamic-workflow run under the same run ID. The
//! handler is thin: the resumable-set gate, the registry swap and the script-hash check live in
//! `port.resume`; the handler takes the port, passes the run ID through and projects the result
//! onto the contract shape. The backgrounded output sends the executor down CreateWorkflow's
//! tracking path.
//!
//! Differences:
//! - A port without `resume` is a port whose `implements(Resume)` is false.
//! - The port's refusal reason is a closed enum here, so the original's `default` branch (a
//!   reason outside the contract) cannot be reached; it is kept as the `_` arm of
//!   `resume_failure_for`, which takes the reason's wire string.
//! - A failed input `parse` or port call is a `CoreError` (`port_failure`).

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunResumeErrorReason,
    DynamicWorkflowRunResumeResult,
};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{ToolPermissionPatternSource, True};
use zc_contracts::tools::resume_workflow_run::{
    RESUME_WORKFLOW_RUN_TOOL_NAME, ResumeWorkflowRunInput, ResumeWorkflowRunOutput,
    ResumeWorkflowRunStatus, resume_workflow_run_input_json_schema,
    resume_workflow_run_input_schema, resume_workflow_run_output_json_schema,
    resume_workflow_run_output_schema,
};

use crate::tool::handlers::list_workflow_runs::{
    RunToolSpec, failed, port_failure, run_tool_entry, to_value, wire,
};
use crate::tool::handlers::workflow_run_introspection::workflow_run_not_found_failure;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure};

const RESUME_WORKFLOW_RUN_TIMEOUT_MS: i64 = 15_000;
/// As CreateWorkflow: the output is one guidance paragraph.
const RESUME_WORKFLOW_RUN_MODEL_BYTES: i64 = 24_000;

/// `RESUME_WORKFLOW_RUN_ERROR_CODE`: independent of the introspection table (1/2); the
/// discriminating key is the message prefix.
pub(crate) mod resume_workflow_run_error_code {
    pub const RESUME_UNAVAILABLE: i64 = 11;
    pub const NOT_RESUMABLE: i64 = 12;
    pub const ALREADY_RUNNING: i64 = 13;
    pub const SCRIPT_MISSING: i64 = 14;
    pub const SCRIPT_MISMATCH: i64 = 15;
    pub const SUPERSEDED: i64 = 16;
    pub const COMPILE_FAILED: i64 = 17;
}

use resume_workflow_run_error_code as code;

/// `RESUME_WORKFLOW_RUN_DESCRIPTION`.
fn resume_workflow_run_description() -> String {
    [
        "Resumes a dynamic-workflow run whose status is `stopped` \u{2014} the user cancelled it, you stopped it with TaskStop, a provider-side error stopped it (expired sign-in, model not in the plan, quota cap), or the process that owned it exited (`interrupted`). The run continues under the same run ID: finished steps are replayed from the journal without spending tokens, unfinished steps are dispatched again. The one stopped run that is NOT resumable is a `superseded` one: an AmendWorkflow replaced it, and its successor is the live run.",
        "",
        "- Takes run_id \u{2014} from CreateWorkflow's or AmendWorkflow's result, from a completion notification, or from GetWorkflowRun / ListWorkflowRuns.",
        "- The resumed run is backgrounded: you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait.",
        "- An `errored` run (the script itself failed) is NOT resumable \u{2014} replaying it would fail the same way. Fix the script and submit it with AmendWorkflow instead. A completed run is not resumable either; a `superseded` run is refused with the successor's ID.",
        "- Stop reason `user` means the user stopped it on purpose: resume it only when the user asks you to; never resume a run the user just cancelled on your own initiative. Reason `model` is your own TaskStop. Reason `provider` means a provider-side error stopped it: resolve the cause with the user first (the stop notification names it), then resume. Reason `interrupted` (the process died) is different: continuing it is usually what the user wants.",
    ]
    .join("\n")
}

/// `workflowResumeUnavailableFailure()`: port absent and method absent answer alike.
fn workflow_resume_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: code::RESUME_UNAVAILABLE,
        message: "workflow_resume_unavailable: this session cannot resume workflow runs \u{2014} workflow execution is not available here. This is a capability gap, not a status problem.".to_string(),
    }
}

/// `resumeFailureFor(reason, runId, detail)`.
fn resume_failure_for(reason: &str, run_id: &str, detail: Option<&str>) -> ToolHandlerFailure {
    let (error_code, message) = match reason {
        "compile_failed" => (
            code::COMPILE_FAILED,
            format!(
                "workflow_run_compile_failed: the stored script of run {run_id} no longer compiles against the current workflow facade, so it cannot be replayed as-is. Rewrite it for the current facade and submit it with AmendWorkflow, which keeps the finished work of this run.{}",
                match detail {
                    None => String::new(),
                    Some(detail) => format!("\n{detail}"),
                }
            ),
        ),
        "not_resumable" => (
            code::NOT_RESUMABLE,
            "workflow_run_not_resumable: this run is not in the resumable set \u{2014} only a `stopped` run can be resumed (any stop reason except `superseded`). An `errored` run needs a corrected script submitted with AmendWorkflow; a completed run has nothing to resume. Check the status with GetWorkflowRun.".to_string(),
        ),
        "superseded" => (
            code::SUPERSEDED,
            format!(
                "workflow_run_superseded: run {run_id} was stopped by an AmendWorkflow and superseded; its unfinished work belongs to the successor run (see GetWorkflowRun's <superseded_by>). Read or amend the successor instead of resuming this run."
            ),
        ),
        "already_running" => (
            code::ALREADY_RUNNING,
            "workflow_run_already_running: this run is already in flight in this session's workflow runtime. Wait for its completion notification instead of resuming it again.".to_string(),
        ),
        "script_missing" => (
            code::SCRIPT_MISSING,
            "workflow_run_script_missing: this run's journal record has no stored script text (it predates script persistence), so there is nothing to re-run. Start a fresh run with CreateWorkflow instead.".to_string(),
        ),
        "script_mismatch" => (
            code::SCRIPT_MISMATCH,
            format!(
                "workflow_run_script_mismatch: the stored script hash for run {run_id} no longer matches the stored script text \u{2014} the journal record was modified by an outside force. Start a fresh run with CreateWorkflow instead."
            ),
        ),
        _ => (
            code::NOT_RESUMABLE,
            format!(
                "workflow_run_not_resumable: the workflow runtime refused to resume run {run_id} (reason: {reason})."
            ),
        ),
    };
    ToolHandlerFailure {
        result: false,
        error_code,
        message,
    }
}

/// `resumeWorkflowRunHandler(input, context)`.
fn resume_workflow_run_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: ResumeWorkflowRunInput =
        zc_schema::zod3::parse(&resume_workflow_run_input_schema(), input)
            .map_err(|error| failed(&error.to_string()))
            .and_then(|value| {
                serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
            })?;

    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        return to_value(workflow_resume_unavailable_failure());
    };
    if !port.implements(DynamicWorkflowRunOptionalMethod::Resume) {
        return to_value(workflow_resume_unavailable_failure());
    }

    match port.resume(&parsed.run_id).map_err(port_failure)? {
        DynamicWorkflowRunResumeResult::Refused { reason, message } => {
            if reason == DynamicWorkflowRunResumeErrorReason::NotFound {
                // The introspection tools' run_not_found key (same key, code and message).
                return to_value(workflow_run_not_found_failure(&parsed.run_id));
            }
            to_value(resume_failure_for(
                &wire(&reason),
                &parsed.run_id,
                message.as_deref(),
            ))
        }
        DynamicWorkflowRunResumeResult::Resumed { run_id, .. } => {
            to_value(ResumeWorkflowRunOutput {
                ok: True,
                response: format!(
                    "The workflow run {run_id} has been resumed and is running in the background. It is still running \u{2014} you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait."
                ),
                status: ResumeWorkflowRunStatus::Backgrounded,
                // backgroundTaskId is the run ID, as in CreateWorkflow's backgrounded output.
                background_task_id: run_id.clone(),
                run_id,
            })
        }
    }
}

/// `formatResumeWorkflowRunModelContent(output)`.
fn format_resume_workflow_run_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&resume_workflow_run_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => {
            ModelMessageContent::Text("ResumeWorkflowRun returned an invalid result.".to_string())
        }
    }
}

/// `resumeWorkflowRunToolEntry`.
pub fn resume_workflow_run_tool_entry() -> ToolEntry {
    run_tool_entry(RunToolSpec {
        capability: "Resume a stopped dynamic-workflow run under the same run ID",
        name: RESUME_WORKFLOW_RUN_TOOL_NAME,
        description: resume_workflow_run_description(),
        // Resuming starts the executor again: the read-only claim does not hold.
        read_only: false,
        permission: "resumeWorkflowRun",
        permission_reason: "resumeWorkflowRun.runConfirmation: resuming continues executing a stopped workflow run",
        // run_id enters the pattern surface (as TaskOutput's task_id).
        pattern_sources: vec![
            ToolPermissionPatternSource::ToolName,
            ToolPermissionPatternSource::Input,
        ],
        timeout_ms: RESUME_WORKFLOW_RUN_TIMEOUT_MS,
        model_bytes: RESUME_WORKFLOW_RUN_MODEL_BYTES,
        cancel_message: "ResumeWorkflowRun resumes the run synchronously and cannot be cancelled",
        propagate_to_adapters: true,
        input_json_schema: resume_workflow_run_input_json_schema(),
        output_json_schema: resume_workflow_run_output_json_schema(),
        input_schema: resume_workflow_run_input_schema(),
        output_schema: resume_workflow_run_output_schema(),
        handler: Arc::new(resume_workflow_run_handler),
        format: format_resume_workflow_run_model_content,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tool::handlers::list_workflow_runs::test_port::ScriptedPort;

    fn resume(answer: Value) -> Value {
        let context = ScriptedPort {
            resume: Some(answer),
            ..Default::default()
        }
        .context();
        (resume_workflow_run_tool_entry().handler)(&json!({ "run_id": "r1" }), &context)
            .expect("ok")
    }

    /// lanes/t7/workflow_runs_probe.ts, lines `rwr*`.
    #[test]
    fn the_resume_answers_as_the_original() {
        let output = resume(json!({ "ok": true, "runId": "r1" }));
        assert_eq!(
            output.to_string(),
            "{\"ok\":true,\"runId\":\"r1\",\"response\":\"The workflow run r1 has been resumed and is running in the background. It is still running \u{2014} you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait.\",\"status\":\"backgrounded\",\"backgroundTaskId\":\"r1\"}"
        );
        let entry = resume_workflow_run_tool_entry();
        let format = entry.format_model_content.as_ref().expect("format");
        assert_eq!(
            format(&output),
            ModelMessageContent::Text(output["response"].as_str().unwrap().to_string())
        );
        let not_found = resume(json!({ "ok": false, "reason": "not_found" }));
        assert_eq!(not_found["errorCode"], 2);
        let compile = resume(json!({ "ok": false, "reason": "compile_failed", "message": "d" }));
        assert_eq!(compile["errorCode"], 17);
        assert!(
            compile["message"]
                .as_str()
                .unwrap()
                .ends_with("which keeps the finished work of this run.\nd")
        );
        let superseded = resume(json!({ "ok": false, "reason": "superseded" }));
        assert_eq!(superseded["errorCode"], 16);
        let no_method = ScriptedPort::default().context();
        let unavailable = (entry.handler)(&json!({ "run_id": "r1" }), &no_method).expect("ok");
        assert_eq!(unavailable["errorCode"], 11);
    }

    #[test]
    fn a_failed_port_call_keeps_the_port_message() {
        let context = ScriptedPort {
            resume: Some(json!({ "ok": true, "runId": "r1" })),
            throws: Some("port down".to_string()),
            ..Default::default()
        }
        .context();
        let error =
            (resume_workflow_run_tool_entry().handler)(&json!({ "run_id": "r1" }), &context)
                .expect_err("throws");
        assert_eq!(error.message, "port down");
    }
}
