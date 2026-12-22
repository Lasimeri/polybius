//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run.ts` (273 lines).
//!
//! GetWorkflowRun: one dynamic-workflow run's progress, final result or failure, as an instant
//! snapshot (TaskOutput is the waiting tool). The handler projects the port's detail onto the
//! contract shape, bounds the roster, holes and artifacts, and adds the `summary` paragraph.
//!
//! Differences:
//! - A port without `getRunDetail` is a port whose `implements(GetRunDetail)` is false.
//! - The output is built as the contract struct and then serialized with its keys in the
//!   original's object order (`runId` ... `artifacts`, then `summary` last), so the bytes match
//!   the original's spread object.
//! - A failed input `parse` or port call is a `CoreError` (`port_failure`).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunDetail, DynamicWorkflowRunOptionalMethod, serialize_workflow_artifact,
};
use zc_contracts::tools::contract::{
    ToolPermissionPatternSource, ToolResultArtifactRetention, ToolResultBudgetArtifact,
    ToolResultBudgetStrategy, True,
};
use zc_contracts::tools::get_workflow_run::{
    GET_WORKFLOW_RUN_MAX_HOLES, GET_WORKFLOW_RUN_TOOL_NAME, GetWorkflowRunArtifact,
    GetWorkflowRunError, GetWorkflowRunInput, GetWorkflowRunOutput, GetWorkflowRunUsage,
    get_workflow_run_input_json_schema, get_workflow_run_input_schema,
    get_workflow_run_output_json_schema, get_workflow_run_output_schema,
};

use crate::tool::executor::workflow_published_artifacts::WORKFLOW_ARTIFACTS_INTROSPECTION_MAX_LINES;
use crate::tool::handlers::get_workflow_run_format::format_get_workflow_run_model_content;
use crate::tool::handlers::get_workflow_run_roster_output::{
    to_get_workflow_run_health, to_get_workflow_run_phases, to_get_workflow_run_subagents,
};
use crate::tool::handlers::get_workflow_run_summary::build_workflow_run_summary;
use crate::tool::handlers::list_workflow_runs::{
    RunToolSpec, convert, failed, port_failure, run_tool_entry, to_value,
};
use crate::tool::handlers::workflow_run_introspection::{
    WORKFLOW_RUN_INTROSPECTION_STEERING, workflow_introspection_unavailable_failure,
    workflow_run_not_found_failure,
};
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext};

const GET_WORKFLOW_RUN_TIMEOUT_MS: i64 = 10_000;
const GET_WORKFLOW_RUN_RESULT_BUDGET_BYTES: i64 = 400_000;
const GET_WORKFLOW_RUN_PERSIST_THRESHOLD_CHARS: usize = 100_000;

/// The original's object order of the output (the spread object, then `summary`).
const OUTPUT_KEY_ORDER: [&str; 29] = [
    "runId",
    "label",
    "labelSource",
    "status",
    "stopReason",
    "resumedFrom",
    "maxConcurrency",
    "subagentModel",
    "modelBindings",
    "scriptPath",
    "supersededBy",
    "ownedByThisSession",
    "possiblyInterrupted",
    "createdAt",
    "updatedAt",
    "generatedAt",
    "usage",
    "actors",
    "logTail",
    "phases",
    "subagents",
    "subagentsTruncated",
    "health",
    "result",
    "error",
    "pendingQuestions",
    "holes",
    "artifacts",
    "summary",
];

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `GET_WORKFLOW_RUN_DESCRIPTION`.
fn get_workflow_run_description() -> String {
    [
        "Returns the current state of one dynamic-workflow run: progress, token usage and the tail of its log() narration while it runs; the final result once it completed; the structured failure if it errored or was stopped.",
        "",
        WORKFLOW_RUN_INTROSPECTION_STEERING,
        "",
        "- Takes run_id \u{2014} from CreateWorkflow's or AmendWorkflow's result, from a completion notification, or from ListWorkflowRuns.",
        "- This is an instant snapshot and never waits. To block until a run THIS session started finishes, use TaskOutput instead: that is the waiting tool. GetWorkflowRun is the right tool when you must not wait, or when the run belongs to another session (TaskOutput cannot see those).",
        "- The `artifacts` section lists what the run published for the user \u{2014} files, documents and live dashboards that are ALREADY shown to them as cards. Refer to one by its title; do not paste its contents back. The one marked `primary` is the deliverable: point the user to it first.",
        "- Three terminal states: `completed`; `errored` (the script itself failed \u{2014} not resumable, amend it); `stopped` with a stop reason \u{2014} `user` (cancelled on purpose: resume only when the user asks), `model` (your own TaskStop), `provider` (a provider-side error such as an expired sign-in, a model missing from the plan or a quota cap \u{2014} the `<error>` block names the cause and the fix; resolve it with the user, then resume), `interrupted` (the process that owned the run exited \u{2014} continuing it is usually what the user wants), `superseded` (an AmendWorkflow replaced it; `<superseded_by>` names the successor \u{2014} read that run instead, never resume this one).",
        "- A stopped run (other than a superseded one) can be continued with ResumeWorkflowRun \u{2014} no rebuild needed, same run ID, same script.",
        "- ANY run \u{2014} completed, stopped, errored, or still running \u{2014} can instead be revised with AmendWorkflow: pass its run ID and the corrected script, and the finished work is imported as cache. When the script itself errored, that is the move \u{2014} fix the script and keep the work that already succeeded, rather than rewriting from scratch.",
    ]
    .join("\n")
}

/// `getWorkflowRunHandler(input, context)`.
fn get_workflow_run_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: GetWorkflowRunInput =
        zc_schema::zod3::parse(&get_workflow_run_input_schema(), input)
            .map_err(|error| failed(&error.to_string()))
            .and_then(|value| {
                serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
            })?;

    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        return to_value(workflow_introspection_unavailable_failure());
    };
    if !port.implements(DynamicWorkflowRunOptionalMethod::GetRunDetail) {
        return to_value(workflow_introspection_unavailable_failure());
    }

    let Some(detail) = port.get_run_detail(&parsed.run_id).map_err(port_failure)? else {
        return to_value(workflow_run_not_found_failure(&parsed.run_id));
    };
    let output = build_get_workflow_run_output(&detail, context, now_ms() as f64)?;
    ordered_output(&output)
}

/// The output object of `detail`, `summary` included.
fn build_get_workflow_run_output(
    detail: &DynamicWorkflowRunDetail,
    context: &ToolExecutionContext,
    generated_at: f64,
) -> Result<GetWorkflowRunOutput, ToolError> {
    let summary = &detail.summary;
    let result = serialize_workflow_artifact(detail.result.as_ref());
    let roster = to_get_workflow_run_subagents(&detail.subagents)?;
    let phases = to_get_workflow_run_phases(detail.phases.as_deref())?;

    let mut output = GetWorkflowRunOutput {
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
        possibly_interrupted: if summary.possibly_interrupted == Some(true) {
            Some(true)
        } else {
            None
        },
        created_at: summary.created_at as f64,
        updated_at: summary.updated_at as f64,
        summary: String::new(),
        generated_at,
        usage: GetWorkflowRunUsage {
            spent_tokens: detail.usage.spent_tokens as f64,
            nodes_observed: detail.usage.nodes_observed as f64,
            nodes_running: detail.usage.nodes_running as f64,
            nodes_completed: detail.usage.nodes_completed as f64,
            nodes_failed: detail.usage.nodes_failed as f64,
        },
        max_concurrency: detail.max_concurrency,
        subagent_model: detail.subagent_model.clone(),
        model_bindings: match &detail.model_bindings {
            None => None,
            Some(bindings) => Some(convert::<_, Map<String, Value>>(bindings)?),
        },
        script_path: detail.script_path.as_deref().map(|path| {
            describe_workflow_script_path(path, Some(context.working_directory.as_str()))
        }),
        actors: detail
            .actors
            .iter()
            .map(convert)
            .collect::<Result<_, _>>()?,
        log_tail: detail
            .log_tail
            .iter()
            .map(convert)
            .collect::<Result<_, _>>()?,
        phases,
        subagents: roster.subagents,
        subagents_truncated: if roster.truncated { Some(True) } else { None },
        health: to_get_workflow_run_health(&detail.health)?,
        result,
        error: match &detail.error {
            None => None,
            Some(error) => Some(convert::<_, GetWorkflowRunError>(error)?),
        },
        pending_questions: match detail.pending_questions.as_ref() {
            None => None,
            Some(pending) if pending.is_empty() => None,
            Some(pending) => Some(pending.iter().map(convert).collect::<Result<_, _>>()?),
        },
        holes: match detail.holes.as_ref() {
            None => None,
            Some(holes) if holes.is_empty() => None,
            Some(holes) => Some(
                holes
                    .iter()
                    .take(GET_WORKFLOW_RUN_MAX_HOLES)
                    .map(convert)
                    .collect::<Result<_, _>>()?,
            ),
        },
        artifacts: match detail.artifacts.as_ref() {
            None => None,
            Some(artifacts) if artifacts.is_empty() => None,
            Some(artifacts) => Some(
                artifacts
                    .iter()
                    .take(WORKFLOW_ARTIFACTS_INTROSPECTION_MAX_LINES)
                    .map(|artifact| {
                        let latest = artifact.versions.last();
                        Ok(GetWorkflowRunArtifact {
                            id: artifact.id.clone(),
                            kind: convert(&artifact.kind)?,
                            title: artifact.title.clone(),
                            version: artifact.version as f64,
                            content_type: artifact.content_type.clone(),
                            bytes: latest.and_then(|latest| latest.bytes).map(|b| b as f64),
                            source_path: artifact.source_path.clone(),
                            item_count: artifact.item_count as f64,
                            primary: artifact.primary,
                        })
                    })
                    .collect::<Result<_, ToolError>>()?,
            ),
        },
    };
    output.summary = build_workflow_run_summary(&output);
    Ok(output)
}

/// The output serialized with its keys in the original's order.
fn ordered_output(output: &GetWorkflowRunOutput) -> Result<Value, ToolError> {
    let Value::Object(mut fields) = to_value(output)? else {
        return Err(failed("GetWorkflowRun output is not an object"));
    };
    let mut ordered = Map::new();
    for key in OUTPUT_KEY_ORDER {
        if let Some(value) = fields.remove(key) {
            ordered.insert(key.to_string(), value);
        }
    }
    ordered.extend(fields);
    Ok(Value::Object(ordered))
}

/// `getWorkflowRunToolEntry`.
pub fn get_workflow_run_tool_entry() -> ToolEntry {
    let mut entry = run_tool_entry(RunToolSpec {
        capability: "Read one dynamic-workflow run's progress, final result, or failure",
        name: GET_WORKFLOW_RUN_TOOL_NAME,
        description: get_workflow_run_description(),
        read_only: true,
        permission: "getWorkflowRun",
        permission_reason: "GetWorkflowRun reads one run's record from the project's run journal",
        pattern_sources: vec![
            ToolPermissionPatternSource::ToolName,
            ToolPermissionPatternSource::Input,
        ],
        timeout_ms: GET_WORKFLOW_RUN_TIMEOUT_MS,
        model_bytes: GET_WORKFLOW_RUN_RESULT_BUDGET_BYTES,
        cancel_message: "GetWorkflowRun reads the run journal synchronously and cannot be cancelled",
        propagate_to_adapters: false,
        input_json_schema: get_workflow_run_input_json_schema(),
        output_json_schema: get_workflow_run_output_json_schema(),
        input_schema: get_workflow_run_input_schema(),
        output_schema: get_workflow_run_output_schema(),
        handler: Arc::new(get_workflow_run_handler),
        format: format_get_workflow_run_model_content,
    });
    // A large result persists as an artifact instead of being truncated.
    entry.max_model_chars = Some(GET_WORKFLOW_RUN_PERSIST_THRESHOLD_CHARS);
    entry.result_artifact_content_type = Some("text/plain".to_string());
    entry.declaration.result_budget.strategy = ToolResultBudgetStrategy::Artifact;
    entry.declaration.result_budget.artifact = Some(ToolResultBudgetArtifact {
        enabled: true,
        retention: Some(ToolResultArtifactRetention::Session),
    });
    entry
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tool::handlers::list_workflow_runs::test_port::ScriptedPort;

    fn detail() -> Value {
        json!({
            "runId": "r1", "label": "Build", "labelSource": "name", "status": "stopped",
            "stopReason": "provider", "ownedByThisSession": false, "possiblyInterrupted": false,
            "createdAt": 1000, "updatedAt": 61000,
            "usage": { "spentTokens": 1234567, "nodesObserved": 4, "nodesRunning": 0,
                       "nodesCompleted": 2, "nodesFailed": 1 },
            "maxConcurrency": 3,
            "actors": [{ "siteId": "s1", "ordinal": 0, "name": "writer" }],
            "logTail": [{ "sequence": 1, "message": "hello <x>", "at": 2000 }],
            "phases": [{ "name": "draft", "state": "done", "rounds": 1, "nodesSettled": 2,
                         "nodesRunning": 0, "enteredAt": 1000, "exitedAt": 31000 }],
            "subagents": [
                { "siteId": "s1", "ordinal": 0, "name": "writer", "state": "done",
                  "stepsSettled": 2, "stepsFailed": 1, "tokens": 1500 },
                { "siteId": "s2", "ordinal": 1, "state": "unfinished", "stepsSettled": 0,
                  "stepsFailed": 0, "tokens": 0,
                  "currentAsk": { "siteId": "s2", "ordinal": 1, "actorSeq": 2,
                                  "instructionsHead": "do the thing" } }
            ],
            "health": { "consecutiveFailures": 1, "cachedSteps": 0, "leftoverRunning": 0,
                        "pendingQuestionsKnown": false },
            "result": { "a": 1 },
            "error": { "code": "boom", "message": "it <broke>" },
            "holes": [{ "siteId": "h1", "ordinal": 0, "name": "fix", "type": "string",
                        "state": "waiting", "since": 40000, "line": 3 }]
        })
    }

    /// lanes/t7/workflow_runs_probe.ts, lines `gwr*` (generatedAt pinned to 100000).
    #[test]
    fn the_run_detail_answers_as_the_original() {
        let port = ScriptedPort {
            run_detail: Some(detail()),
            ..Default::default()
        };
        let context = port.context();
        let detail: DynamicWorkflowRunDetail = serde_json::from_value(detail()).unwrap();
        let output = build_get_workflow_run_output(&detail, &context, 100_000.0).unwrap();
        let value = ordered_output(&output).unwrap();
        assert_eq!(
            value.to_string(),
            concat!(
                r#"{"runId":"r1","label":"Build","labelSource":"name","status":"stopped","stopReason":"provider","maxConcurrency":3,"ownedByThisSession":false,"createdAt":1000,"updatedAt":61000,"generatedAt":100000,"usage":{"spentTokens":1234567,"nodesObserved":4,"nodesRunning":0,"nodesCompleted":2,"nodesFailed":1},"actors":[{"siteId":"s1","ordinal":0,"name":"writer"}],"logTail":[{"sequence":1,"message":"hello <x>","at":2000}],"phases":[{"name":"draft","state":"done","rounds":1,"nodesSettled":2,"nodesRunning":0,"enteredAt":1000,"exitedAt":31000}],"subagents":[{"siteId":"s1","ordinal":0,"name":"writer","state":"done","stepsSettled":2,"stepsFailed":1,"tokens":1500},{"siteId":"s2","ordinal":1,"state":"unfinished","currentAsk":{"siteId":"s2","ordinal":1,"actorSeq":2,"instructionsHead":"do the thing"},"stepsSettled":0,"stepsFailed":0,"tokens":0}],"health":{"consecutiveFailures":1,"cachedSteps":0,"pendingQuestionsKnown":false},"result":"{\n  \"a\": 1\n}","error":{"code":"boom","message":"it <broke>"},"holes":[{"siteId":"h1","ordinal":0,"name":"fix","type":"string","state":"waiting","since":40000}],"#,
                r#""summary":"Stopped (provider) 39s ago after 1m 00s, across 1 phase. 3 steps settled, 1 failed, 1,234,567 tokens. Failure: boom. Pending questions are unknown from this session. 1 hole awaiting your code. Owned by another session."}"#
            )
        );
        let format = get_workflow_run_tool_entry().format_model_content.unwrap();
        let expected = concat!(
            "<summary>Stopped (provider) 39s ago after 1m 00s, across 1 phase. 3 steps settled, 1 failed, 1,234,567 tokens. Failure: boom. Pending questions are unknown from this session. 1 hole awaiting your code. Owned by another session.</summary>\n\n",
            "<run_id>r1</run_id>\n\n<label source=\"name\">Build</label>\n\n<status>stopped</status>\n\n<stop_reason>provider</stop_reason>\n\n<max_concurrency>3</max_concurrency>\n\n<owned_by_this_session>false</owned_by_this_session>\n\n",
            "<created_at>1970-01-01T00:00:01.000Z (1m 39s ago)</created_at>\n\n<updated_at>1970-01-01T00:01:01.000Z (39s ago)</updated_at>\n\n",
            "<pending_questions>Unknown: pending questions are tracked only by the process that owns the run, and this session does not. Resuming the run will re-ask any question its subagent still needs answered.</pending_questions>\n\n",
            "<holes>\n[h1] \"fix\": string \u{2014} waiting 1m 00s\n\nEach waiting hole parks one branch of the script until you supply its body, and nothing times out on its behalf. Read the run's draft for context, write only the statements of the hole's function returning its type, and call FillWorkflowHole with run_id=\"r1\" and the hole id in brackets as hole_id. The rest of the run keeps running meanwhile.\n</holes>\n\n",
            "<health>consecutive_failures=1  cached_steps=0</health>\n\n<phases>\n1. draft  done  1 round  2 steps settled  30s\n</phases>\n\n",
            "<subagents>\nwriter  s1@0  done        2 steps, 1 failed  1,500 tokens\n        s2@1  unfinished  s2@1 (step 3) was in flight at the stop\n  task: do the thing\n</subagents>\n\n",
            "<log_tail>\n[1]  1m 38s ago  hello &lt;x&gt;\n</log_tail>\n\n",
            "<usage>spent_tokens=1234567 nodes_observed=4 nodes_running=0 nodes_completed=2 nodes_failed=1</usage>\n\n",
            "<result>\n{\n  \"a\": 1\n}\n</result>\n\n<error code=\"boom\">it &lt;broke&gt;</error>\n\n",
            "<resumable>This run can be continued with ResumeWorkflowRun \u{2014} it will resume under the same run ID, replaying finished steps and re-dispatching the unfinished ones. A provider-side error stopped it: resolve the cause named in <error> with the user before resuming, or it will stop again the same way. The script must be byte-for-byte the one this run was started with; to change it, see <amendable>.</resumable>\n\n",
            "<amendable>This run can be superseded by a revised script: call AmendWorkflow with `run_id: \"r1\"` and your new script. That mints a NEW run and imports this one's finished work as a warm cache \u{2014} matched per named subagent along its conversation prefix \u{2014} so steps you did not change settle from cache at zero tokens and only the revised part runs live. To change only its settings (max_concurrency, subagent_model, name), omit both `script` and `path`: the new run keeps this run's script. Use it when the script or a setting needs to change; use ResumeWorkflowRun to continue it unchanged. A run stopped because its script was wrong is amended now, not after the user asks: the cache holds everything that settled before the stop, and waiting buys nothing.</amendable>"
        );
        assert_eq!(
            format(&value),
            zc_contracts::model::index::ModelMessageContent::Text(expected.to_string())
        );
    }

    #[test]
    fn an_unknown_run_answers_run_not_found() {
        let context = ScriptedPort {
            run_detail: Some(Value::Null),
            ..Default::default()
        }
        .context();
        let output =
            (get_workflow_run_tool_entry().handler)(&json!({ "run_id": "nope" }), &context)
                .expect("ok");
        assert_eq!(output["errorCode"], 2);
    }
}
