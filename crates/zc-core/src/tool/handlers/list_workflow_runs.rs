//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/list-workflow-runs.ts` (195 lines).
//!
//! ListWorkflowRuns: the dynamic-workflow runs of this project (the session's working
//! directory), cross-session history included. The handler is thin: the run service hands
//! labels, ownership, status and timestamps over cooked; the handler takes the port, pins the
//! cwd to the session's working directory and projects the result onto the contract shape.
//!
//! Differences:
//! - A port without `listRuns` is a port whose `implements(ListRuns)` is false; both answer the
//!   introspection-unavailable failure, as the original's `typeof` probe does.
//! - A failed input `parse` or port call is a `CoreError` (`port_failure`, the port's bare
//!   message, as in cron.rs).

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunListQuery, DynamicWorkflowRunOptionalMethod,
};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::list_workflow_runs::{
    LIST_WORKFLOW_RUNS_TOOL_NAME, ListWorkflowRunsInput, ListWorkflowRunsOutput,
    ListWorkflowRunsRun, list_workflow_runs_input_json_schema, list_workflow_runs_input_schema,
    list_workflow_runs_output_json_schema, list_workflow_runs_output_schema,
};

use crate::tool::handlers::workflow_run_introspection::{
    WORKFLOW_RUN_INTROSPECTION_STEERING, WorkflowRunAttributeValue, format_workflow_run_timestamp,
    workflow_introspection_unavailable_failure, workflow_run_attribute,
};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const LIST_WORKFLOW_RUNS_TIMEOUT_MS: i64 = 10_000;
/// As CreateWorkflow: the list is light on purpose; 24k holds 50 rows with room to spare.
const LIST_WORKFLOW_RUNS_MODEL_BYTES: i64 = 24_000;

pub(crate) fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

/// A rejected port call: the thrown `Error` itself, as a foreign thrown value, so the executor's
/// result has its `name` as `type` and its message (lanes/t7/port_error_probe.ts; no `stack`).
pub(crate) fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
        PortError::Failed { name, message } => crate::tool::types::foreign_thrown_tool_error(
            crate::runtime::types::RuntimeError::named(name, message),
        ),
    }
}

pub(crate) fn to_value<T: serde::Serialize>(value: T) -> Result<Value, ToolError> {
    serde_json::to_value(value).map_err(|error| failed(&error.to_string()))
}

/// Re-reads a value through serde into a sibling type of the same wire shape.
pub(crate) fn convert<T: serde::Serialize, U: serde::de::DeserializeOwned>(
    value: &T,
) -> Result<U, ToolError> {
    serde_json::to_value(value)
        .and_then(serde_json::from_value)
        .map_err(|error| failed(&error.to_string()))
}

/// `LIST_WORKFLOW_RUNS_DESCRIPTION`.
fn list_workflow_runs_description() -> String {
    [
        "Lists this project's dynamic-workflow runs (the session's working directory is the project key), most recently updated first. Includes runs started by other sessions \u{2014} the run journal is per-project, not per-session.",
        "",
        WORKFLOW_RUN_INTROSPECTION_STEERING,
        "",
        "- Each row gives the run ID, its label, lifecycle status, whether this session started it, tokens spent, and timestamps.",
        "- `possibly_interrupted=\"true\"` means this session cannot confirm the run is still alive: it may be a leftover from a process that exited, or a sibling session's run still in flight. It is an annotation, not a verdict \u{2014} do not report it as a failure.",
        "- Pass a run ID to GetWorkflowRun for progress detail, the log tail, the final result, or the failure.",
        "- Three terminal states: `completed`; `errored` (the script itself failed); `stopped` with `stop_reason` \u{2014} `user` (cancelled on purpose: resume only when the user asks), `model` (your own TaskStop), `provider` (a provider-side error stopped it: read GetWorkflowRun for the cause, resolve it with the user, then resume), `interrupted` (the owning process exited: continuing it is usually what the user wants), `superseded` (an AmendWorkflow replaced it; `superseded_by` names the live successor \u{2014} never resume a superseded run).",
        "- Any stopped run other than a superseded one can be continued with ResumeWorkflowRun \u{2014} no rebuild needed, same run ID, same script. An errored run cannot.",
        "- ANY run here \u{2014} completed, stopped, errored, or still running \u{2014} can instead be revised with AmendWorkflow: pass its run ID and the corrected script; the new run imports the old one's finished work as a warm cache (and stops it first if it is still running). A run whose script errored is the case to reach for it \u{2014} fix the script instead of rewriting the workflow from scratch. `resumed_from` on a row names the run it was amended from.",
    ]
    .join("\n")
}

/// `listWorkflowRunsHandler(input, context)`.
fn list_workflow_runs_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: ListWorkflowRunsInput =
        zc_schema::zod3::parse(&list_workflow_runs_input_schema(), input)
            .map_err(|error| failed(&error.to_string()))
            .and_then(|value| {
                serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
            })?;

    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        return to_value(workflow_introspection_unavailable_failure());
    };
    if !port.implements(DynamicWorkflowRunOptionalMethod::ListRuns) {
        return to_value(workflow_introspection_unavailable_failure());
    }

    let query = DynamicWorkflowRunListQuery {
        // The cwd is always the session's working directory, matched literally.
        cwd: context.working_directory.clone(),
        // The input schema clamps the bound to [1, 50].
        limit: parsed.limit,
        statuses: match &parsed.statuses {
            None => None,
            Some(statuses) => Some(convert(statuses)?),
        },
    };
    let result = port.list_runs(&query).map_err(port_failure)?;

    let mut runs = Vec::with_capacity(result.runs.len());
    for item in &result.runs {
        let summary = &item.summary;
        runs.push(ListWorkflowRunsRun {
            run_id: summary.run_id.clone(),
            label: summary.label.clone(),
            label_source: convert(&summary.label_source)?,
            status: convert(&summary.status)?,
            stop_reason: match &summary.stop_reason {
                None => None,
                Some(reason) => Some(convert(reason)?),
            },
            resumed_from: summary.resumed_from.clone(),
            superseded_by: summary.superseded_by.clone(),
            owned_by_this_session: summary.owned_by_this_session,
            // Present only when true: `false` would hang a noise field on every row.
            possibly_interrupted: if summary.possibly_interrupted == Some(true) {
                Some(true)
            } else {
                None
            },
            created_at: summary.created_at as f64,
            updated_at: summary.updated_at as f64,
            spent_tokens: item.spent_tokens as f64,
        });
    }
    to_value(ListWorkflowRunsOutput {
        runs,
        truncated: if result.truncated == Some(true) {
            Some(true)
        } else {
            None
        },
    })
}

/// `formatListWorkflowRunsModelContent(output)`: one container and one line per run.
fn format_list_workflow_runs_model_content(output: &Value) -> ModelMessageContent {
    let invalid =
        || ModelMessageContent::Text("ListWorkflowRuns returned an invalid result.".to_string());
    let Ok(parsed) = zc_schema::zod3::parse(&list_workflow_runs_output_schema(), output) else {
        return invalid();
    };
    let Ok(parsed) = serde_json::from_value::<ListWorkflowRunsOutput>(parsed) else {
        return invalid();
    };
    let runs = &parsed.runs;
    let truncated = parsed.truncated == Some(true);
    let mut header = vec![workflow_run_attribute(
        "count",
        WorkflowRunAttributeValue::Number(runs.len() as f64),
    )];
    if truncated {
        header.push(workflow_run_attribute(
            "truncated",
            WorkflowRunAttributeValue::Boolean(true),
        ));
    }
    let header = header.join(" ");

    if runs.is_empty() {
        return ModelMessageContent::Text(format!(
            "<workflow_runs {header}>\nNo workflow runs recorded for this project.\n</workflow_runs>"
        ));
    }

    let mut lines = vec![format!("<workflow_runs {header}>")];
    for run in runs {
        let status = wire(&run.status);
        let mut row = vec![
            "<run".to_string(),
            workflow_run_attribute("id", WorkflowRunAttributeValue::Text(&run.run_id)),
            workflow_run_attribute("status", WorkflowRunAttributeValue::Text(&status)),
        ];
        if let Some(reason) = &run.stop_reason {
            let reason = wire(reason);
            row.push(workflow_run_attribute(
                "stop_reason",
                WorkflowRunAttributeValue::Text(&reason),
            ));
        }
        if let Some(from) = &run.resumed_from {
            row.push(workflow_run_attribute(
                "resumed_from",
                WorkflowRunAttributeValue::Text(from),
            ));
        }
        if let Some(by) = &run.superseded_by {
            row.push(workflow_run_attribute(
                "superseded_by",
                WorkflowRunAttributeValue::Text(by),
            ));
        }
        let label_source = wire(&run.label_source);
        row.push(workflow_run_attribute(
            "label",
            WorkflowRunAttributeValue::Text(&run.label),
        ));
        row.push(workflow_run_attribute(
            "label_source",
            WorkflowRunAttributeValue::Text(&label_source),
        ));
        row.push(workflow_run_attribute(
            "owned_by_this_session",
            WorkflowRunAttributeValue::Boolean(run.owned_by_this_session),
        ));
        if run.possibly_interrupted == Some(true) {
            row.push(workflow_run_attribute(
                "possibly_interrupted",
                WorkflowRunAttributeValue::Boolean(true),
            ));
        }
        row.push(workflow_run_attribute(
            "spent_tokens",
            WorkflowRunAttributeValue::Number(run.spent_tokens),
        ));
        let created = format_workflow_run_timestamp(run.created_at);
        let updated = format_workflow_run_timestamp(run.updated_at);
        row.push(workflow_run_attribute(
            "created_at",
            WorkflowRunAttributeValue::Text(&created),
        ));
        row.push(workflow_run_attribute(
            "updated_at",
            WorkflowRunAttributeValue::Text(&updated),
        ));
        row.push("/>".to_string());
        lines.push(row.join(" "));
    }
    lines.push("</workflow_runs>".to_string());
    ModelMessageContent::Text(lines.join("\n"))
}

/// `value` serialized with the keys of `order` first, in that order (the original's object
/// literal order), then any other key; serde's struct order is the contract's field order.
pub(crate) fn to_ordered_value<T: serde::Serialize>(
    value: &T,
    order: &[&str],
) -> Result<Value, ToolError> {
    let Value::Object(mut fields) = to_value(value)? else {
        return Err(failed("the output is not an object"));
    };
    let mut ordered = serde_json::Map::new();
    for key in order {
        if let Some(field) = fields.remove(*key) {
            ordered.insert((*key).to_string(), field);
        }
    }
    ordered.extend(fields);
    Ok(Value::Object(ordered))
}

/// The wire string of a serde enum (`run.status` as the original's string).
pub(crate) fn wire<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// The fields in which the workflow run tools' entries differ (ListWorkflowRuns,
/// GetWorkflowRun, ResumeWorkflowRun, ListSavedWorkflows share one entry shape: deferred,
/// concurrent-safe, not destructive, low risk, no approval, scope `none`, a timed timeout
/// without call override, an uncancellable call, a truncating head-preview budget).
pub(crate) struct RunToolSpec {
    pub capability: &'static str,
    pub name: &'static str,
    pub description: String,
    pub read_only: bool,
    pub permission: &'static str,
    pub permission_reason: &'static str,
    pub pattern_sources: Vec<ToolPermissionPatternSource>,
    pub timeout_ms: i64,
    pub model_bytes: i64,
    pub cancel_message: &'static str,
    pub propagate_to_adapters: bool,
    pub input_json_schema: zc_contracts::model::index::JsonSchema,
    pub output_json_schema: zc_contracts::model::index::JsonSchema,
    pub input_schema: zc_schema::Schema,
    pub output_schema: zc_schema::Schema,
    pub handler: crate::tool::types::ToolHandler,
    pub format: fn(&Value) -> ModelMessageContent,
}

/// The entry of a [`RunToolSpec`].
pub(crate) fn run_tool_entry(spec: RunToolSpec) -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: spec.capability.to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: spec.input_json_schema,
            output_schema: spec.output_json_schema,
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: spec.permission.to_string(),
                reason: spec.permission_reason.to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: spec.pattern_sources,
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: spec.model_bytes,
                max_model_bytes: spec.model_bytes,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(spec.model_bytes),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: true,
                policy: TimedToolTimeoutPolicy {
                    default_ms: spec.timeout_ms,
                    max_ms: Some(spec.timeout_ms),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: spec.cancel_message.to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: spec.propagate_to_adapters,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        retain_execution: None,
        aliases: Vec::new(),
        model_content_protection: None,
        max_model_chars: None,
        result_artifact_content_type: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: None,
            name: spec.name.to_string(),
            description: Some(spec.description),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: spec.read_only,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(spec.timeout_ms),
            max_output_bytes: Some(spec.model_bytes),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: spec.handler,
        resolve_model_contract: None,
        validate_input: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_model_content: Some(Arc::new(spec.format)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
        runtime_input_schema: Some(spec.input_schema),
        runtime_output_schema: Some(spec.output_schema),
    }
}

/// `listWorkflowRunsToolEntry`.
pub fn list_workflow_runs_tool_entry() -> ToolEntry {
    run_tool_entry(RunToolSpec {
        capability: "List this project's dynamic-workflow runs, including runs from other sessions",
        name: LIST_WORKFLOW_RUNS_TOOL_NAME,
        description: list_workflow_runs_description(),
        read_only: true,
        permission: "listWorkflowRuns",
        permission_reason: "ListWorkflowRuns reads the run journal for the current project",
        // No path subject in the input (the cwd comes from the session context).
        pattern_sources: vec![ToolPermissionPatternSource::ToolName],
        timeout_ms: LIST_WORKFLOW_RUNS_TIMEOUT_MS,
        model_bytes: LIST_WORKFLOW_RUNS_MODEL_BYTES,
        cancel_message: "ListWorkflowRuns reads the run journal synchronously and cannot be cancelled",
        propagate_to_adapters: false,
        input_json_schema: list_workflow_runs_input_json_schema(),
        output_json_schema: list_workflow_runs_output_json_schema(),
        input_schema: list_workflow_runs_input_schema(),
        output_schema: list_workflow_runs_output_schema(),
        handler: Arc::new(list_workflow_runs_handler),
        format: format_list_workflow_runs_model_content,
    })
}

/// A scripted run port the workflow run tools' tests share: each optional method answers the
/// JSON it holds (deserialized into the port's type), is absent when `None`, and every call's
/// arguments are recorded as JSON.
#[cfg(test)]
pub(crate) mod test_port {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::interfaces::dynamic_workflow_run_hole_port::FillWorkflowHoleResult;
    use zc_contracts::interfaces::dynamic_workflow_run_port::{
        DynamicWorkflowRunCancelInitiator, DynamicWorkflowRunDetail, DynamicWorkflowRunEventPage,
        DynamicWorkflowRunEventsResult, DynamicWorkflowRunFillHoleRequest,
        DynamicWorkflowRunListQuery, DynamicWorkflowRunListResult,
        DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunPort, DynamicWorkflowRunResumeResult,
        DynamicWorkflowRunSnapshot, DynamicWorkflowRunSubmitRequest,
        DynamicWorkflowRunSubmitResult,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::CancelToken;

    use crate::tool::types::ToolExecutionContext;

    #[derive(Default)]
    pub(crate) struct ScriptedPort {
        pub list_runs: Option<Value>,
        pub run_detail: Option<Value>,
        pub script: Option<Value>,
        pub resume: Option<Value>,
        pub fill_hole: Option<FillWorkflowHoleResult>,
        /// `Some(message)`: every scripted method throws `new Error(message)`.
        pub throws: Option<String>,
        pub calls: Mutex<Vec<(String, Value)>>,
    }

    impl ScriptedPort {
        fn answer<T: serde::de::DeserializeOwned>(
            &self,
            method: &str,
            args: Value,
            slot: &Option<Value>,
        ) -> Result<T, PortError> {
            self.calls.lock().unwrap().push((method.to_string(), args));
            if let Some(message) = &self.throws {
                return Err(PortError::failed(message.clone()));
            }
            let value = slot.clone().expect("scripted");
            Ok(serde_json::from_value(value).expect("scripted answer"))
        }

        pub(crate) fn context(self) -> ToolExecutionContext {
            let mut context =
                ToolExecutionContext::new("c", "s", "work", "work", CancelToken::new());
            context.dynamic_workflow_run_port = Some(Arc::new(self));
            context
        }
    }

    impl DynamicWorkflowRunPort for ScriptedPort {
        fn implements(&self, method: DynamicWorkflowRunOptionalMethod) -> bool {
            match method {
                DynamicWorkflowRunOptionalMethod::ListRuns => self.list_runs.is_some(),
                DynamicWorkflowRunOptionalMethod::GetRunDetail => self.run_detail.is_some(),
                DynamicWorkflowRunOptionalMethod::GetScript => self.script.is_some(),
                DynamicWorkflowRunOptionalMethod::Resume => self.resume.is_some(),
                DynamicWorkflowRunOptionalMethod::FillHole => self.fill_hole.is_some(),
                _ => false,
            }
        }
        fn submit(
            &self,
            _request: &DynamicWorkflowRunSubmitRequest,
            _cancel: &CancelToken,
        ) -> Result<DynamicWorkflowRunSubmitResult, PortError> {
            Err(PortError::Unsupported { method: "submit" })
        }
        fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            match &self.throws {
                Some(message) => Err(PortError::failed(message.clone())),
                None => Ok(None),
            }
        }
        fn wait_for_task(
            &self,
            _task_id: &str,
            _cancel: &CancelToken,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            Ok(None)
        }
        fn cancel(
            &self,
            _run_id: &str,
            _initiator: Option<&DynamicWorkflowRunCancelInitiator>,
        ) -> Result<bool, PortError> {
            Ok(false)
        }
        fn list_events(
            &self,
            _run_id: &str,
            _options: &DynamicWorkflowRunEventPage,
        ) -> Result<DynamicWorkflowRunEventsResult, PortError> {
            Err(PortError::Unsupported {
                method: "listEvents",
            })
        }
        fn list_runs(
            &self,
            query: &DynamicWorkflowRunListQuery,
        ) -> Result<DynamicWorkflowRunListResult, PortError> {
            let args = serde_json::to_value(query).unwrap();
            self.answer("listRuns", args, &self.list_runs)
        }
        fn get_run_detail(
            &self,
            run_id: &str,
        ) -> Result<Option<DynamicWorkflowRunDetail>, PortError> {
            self.answer("getRunDetail", json!(run_id), &self.run_detail)
        }
        fn get_script(&self, run_id: &str) -> Result<Option<String>, PortError> {
            self.answer("getScript", json!(run_id), &self.script)
        }
        fn resume(&self, run_id: &str) -> Result<DynamicWorkflowRunResumeResult, PortError> {
            self.answer("resume", json!(run_id), &self.resume)
        }
        fn fill_hole(
            &self,
            request: &DynamicWorkflowRunFillHoleRequest,
        ) -> Result<FillWorkflowHoleResult, PortError> {
            self.calls
                .lock()
                .unwrap()
                .push(("fillHole".to_string(), json!(format!("{request:?}"))));
            if let Some(message) = &self.throws {
                return Err(PortError::failed(message.clone()));
            }
            Ok(self.fill_hole.clone().expect("scripted"))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::test_port::ScriptedPort;
    use super::*;

    fn text(content: ModelMessageContent) -> String {
        match content {
            ModelMessageContent::Text(text) => text,
            other => panic!("not text: {other:?}"),
        }
    }

    fn runs() -> Value {
        json!({
            "runs": [
                { "runId": "r1", "label": "Build  the\nthing", "labelSource": "name",
                  "status": "stopped", "stopReason": "user", "resumedFrom": "r0",
                  "ownedByThisSession": true, "possiblyInterrupted": true,
                  "createdAt": 1700000000000_i64, "updatedAt": 1700000123456_i64,
                  "spentTokens": 1234 },
                { "runId": "r2", "label": "a<b>&\"c\"", "labelSource": "script",
                  "status": "running", "supersededBy": "r3", "ownedByThisSession": false,
                  "possiblyInterrupted": false, "createdAt": 1, "updatedAt": 2, "spentTokens": 0 }
            ],
            "truncated": true
        })
    }

    /// lanes/t7/workflow_runs_probe.ts, lines `lwrQuery` to `lwrNoMethod`.
    #[test]
    fn the_list_answers_as_the_original() {
        let port = ScriptedPort {
            list_runs: Some(runs()),
            ..Default::default()
        };
        let context = port.context();
        let entry = list_workflow_runs_tool_entry();
        let output = (entry.handler)(&json!({ "limit": 99, "statuses": ["running"] }), &context)
            .expect("ok");
        assert_eq!(
            output.to_string(),
            r#"{"runs":[{"runId":"r1","label":"Build  the\nthing","labelSource":"name","status":"stopped","stopReason":"user","resumedFrom":"r0","ownedByThisSession":true,"possiblyInterrupted":true,"createdAt":1700000000000,"updatedAt":1700000123456,"spentTokens":1234},{"runId":"r2","label":"a<b>&\"c\"","labelSource":"script","status":"running","supersededBy":"r3","ownedByThisSession":false,"createdAt":1,"updatedAt":2,"spentTokens":0}],"truncated":true}"#
        );
        let format = entry.format_model_content.as_ref().expect("format");
        assert_eq!(
            text(format(&output)),
            "<workflow_runs count=\"2\" truncated=\"true\">\n<run id=\"r1\" status=\"stopped\" stop_reason=\"user\" resumed_from=\"r0\" label=\"Build the thing\" label_source=\"name\" owned_by_this_session=\"true\" possibly_interrupted=\"true\" spent_tokens=\"1234\" created_at=\"2023-11-14T22:13:20.000Z\" updated_at=\"2023-11-14T22:15:23.456Z\" />\n<run id=\"r2\" status=\"running\" superseded_by=\"r3\" label=\"a&lt;b&gt;&amp;&quot;c&quot;\" label_source=\"script\" owned_by_this_session=\"false\" spent_tokens=\"0\" created_at=\"1970-01-01T00:00:00.001Z\" updated_at=\"1970-01-01T00:00:00.002Z\" />\n</workflow_runs>"
        );
        assert_eq!(
            text(format(&json!({ "runs": [] }))),
            "<workflow_runs count=\"0\">\nNo workflow runs recorded for this project.\n</workflow_runs>"
        );
        assert_eq!(
            text(format(&json!({ "runs": 1 }))),
            "ListWorkflowRuns returned an invalid result."
        );
        let no_port =
            ToolExecutionContext::new("c", "s", "work", "work", zc_rt::CancelToken::new());
        let unavailable = (entry.handler)(&json!({}), &no_port).expect("ok");
        assert_eq!(unavailable["errorCode"], 1);
        assert_eq!(
            unavailable["message"],
            "workflow_introspection_unavailable: this session cannot read workflow runs \u{2014} workflow execution is not available here, so no run history is reachable. This is a capability gap, not an empty project."
        );
        let no_method = ScriptedPort::default().context();
        assert_eq!(
            (entry.handler)(&json!({}), &no_method).expect("ok"),
            unavailable
        );
    }

    #[test]
    fn the_query_pins_the_cwd_and_clamps_the_limit() {
        let port = Arc::new(ScriptedPort {
            list_runs: Some(json!({ "runs": [] })),
            ..Default::default()
        });
        let mut context =
            ToolExecutionContext::new("c", "s", "work", "work", zc_rt::CancelToken::new());
        context.dynamic_workflow_run_port = Some(port.clone());
        let entry = list_workflow_runs_tool_entry();
        (entry.handler)(&json!({ "limit": 99, "statuses": ["running"] }), &context).expect("ok");
        let calls = port.calls.lock().unwrap();
        assert_eq!(
            calls[0].1.to_string(),
            r#"{"cwd":"work","limit":50,"statuses":["running"]}"#
        );
    }
}
