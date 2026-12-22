//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run-format.ts`
//! (304 lines): GetWorkflowRun's model content, a sequence of XML-ish blocks: the summary,
//! identity, pending questions, holes, situation (from get_workflow_run_format_roster.rs),
//! usage, outcome and routing hints.
//!
//! Differences: the output is re-read with the contract schema (zod 3) and then into the
//! contract struct; either failing answers the invalid-result line. The `<error>` block of a
//! provider stop hands the contract's error to `formatWorkflowProviderStopError`, which takes
//! the port's error type of the same wire shape (re-read through serde). An artifact line is
//! `formatPublishedArtifactLine` of a `PublishedArtifactSummary` built from the output's
//! artifact (the original passes the artifact object itself, structurally).

use serde_json::Value;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunError;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::get_workflow_run::{GetWorkflowRunOutput, get_workflow_run_output_schema};
use zc_contracts::tools::list_workflow_runs::{WorkflowRunLifecycleStatus, WorkflowRunStopReason};

use crate::runtime_task::workflow_notification_copy::format_workflow_provider_stop_error;
use crate::tool::executor::workflow_published_artifacts::{
    PublishedArtifactSummary, format_published_artifact_line,
};
use crate::tool::handlers::get_workflow_run_format_roster::{
    format_workflow_run_health_block, format_workflow_run_log_tail_block,
    format_workflow_run_phases_block, format_workflow_run_subagents_block, strip_ago,
};
use crate::tool::handlers::list_workflow_runs::wire;
use crate::tool::handlers::workflow_run_introspection::{
    WorkflowRunAttributeValue, escape_workflow_run_text, format_relative_age,
    format_workflow_run_instant, format_workflow_run_timestamp, workflow_run_attribute,
};

const PENDING_QUESTIONS_UNKNOWN: &str = "Unknown: pending questions are tracked only by the process that owns the run, and this session does not. Resuming the run will re-ask any question its subagent still needs answered.";

const PENDING_QUESTIONS_INSTRUCTION: &str = "Each of these subagents is parked waiting for an answer and nothing times out on its behalf. Answer one with ResolveWorkflowQuestion using the ID in brackets. The rest of the run keeps running meanwhile.";

fn is_terminal(status: WorkflowRunLifecycleStatus) -> bool {
    matches!(
        status,
        WorkflowRunLifecycleStatus::Completed
            | WorkflowRunLifecycleStatus::Errored
            | WorkflowRunLifecycleStatus::Stopped
    )
}

fn number(value: f64) -> String {
    zc_json::number::to_js_string(value)
}

/// `formatGetWorkflowRunModelContent(output)`.
pub fn format_get_workflow_run_model_content(output: &Value) -> ModelMessageContent {
    let invalid =
        || ModelMessageContent::Text("GetWorkflowRun returned an invalid result.".to_string());
    let Ok(parsed) = zc_schema::zod3::parse(&get_workflow_run_output_schema(), output) else {
        return invalid();
    };
    let Ok(run) = serde_json::from_value::<GetWorkflowRunOutput>(parsed) else {
        return invalid();
    };
    let terminal = is_terminal(run.status);

    let mut blocks = vec![format!(
        "<summary>{}</summary>",
        escape_workflow_run_text(&run.summary)
    )];
    blocks.extend(identity_blocks(&run));
    blocks.extend(pending_question_blocks(&run));
    blocks.extend(hole_blocks(&run));
    blocks.push(format_workflow_run_health_block(&run, terminal));
    blocks.extend(format_workflow_run_phases_block(&run, terminal));
    blocks.push(format_workflow_run_subagents_block(&run));
    blocks.push(format_workflow_run_log_tail_block(&run));
    blocks.push(usage_block(&run));
    blocks.extend(outcome_blocks(&run));
    blocks.extend(routing_blocks(&run));
    ModelMessageContent::Text(blocks.join("\n\n"))
}

/// `identityBlocks(run)`.
fn identity_blocks(run: &GetWorkflowRunOutput) -> Vec<String> {
    let label_source = wire(&run.label_source);
    let mut blocks = vec![
        format!("<run_id>{}</run_id>", escape_workflow_run_text(&run.run_id)),
        format!(
            "<label {}>{}</label>",
            workflow_run_attribute("source", WorkflowRunAttributeValue::Text(&label_source)),
            escape_workflow_run_text(&run.label)
        ),
        format!(
            "<status>{}</status>",
            escape_workflow_run_text(&wire(&run.status))
        ),
    ];
    if let Some(reason) = &run.stop_reason {
        blocks.push(format!(
            "<stop_reason>{}</stop_reason>",
            escape_workflow_run_text(&wire(reason))
        ));
    }
    if let Some(from) = &run.resumed_from {
        blocks.push(format!(
            "<resumed_from>{}</resumed_from>",
            escape_workflow_run_text(from)
        ));
    }
    if let Some(max) = run.max_concurrency {
        blocks.push(format!("<max_concurrency>{max}</max_concurrency>"));
    }
    if let Some(model) = &run.subagent_model {
        blocks.push(format!(
            "<subagent_model>{}</subagent_model>",
            escape_workflow_run_text(model)
        ));
    }
    if let Some(bindings) = run.model_bindings.as_ref().filter(|map| !map.is_empty()) {
        let lines: Vec<String> = bindings
            .iter()
            .map(|(name, canonical)| {
                let canonical = match canonical {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                format!(
                    "\"{}\" = {}",
                    escape_workflow_run_text(name),
                    escape_workflow_run_text(&canonical)
                )
            })
            .collect();
        blocks.push(format!(
            "<script_models>\n{}\n</script_models>",
            lines.join("\n")
        ));
    }
    if let Some(by) = &run.superseded_by {
        blocks.push(format!(
            "<superseded_by>{}</superseded_by>",
            escape_workflow_run_text(by)
        ));
    }
    blocks.push(format!(
        "<owned_by_this_session>{}</owned_by_this_session>",
        run.owned_by_this_session
    ));
    if run.possibly_interrupted == Some(true) {
        blocks.push("<possibly_interrupted>true \u{2014} this session cannot confirm the run is still alive</possibly_interrupted>".to_string());
    }
    blocks.push(format!(
        "<created_at>{}</created_at>",
        format_workflow_run_instant(run.generated_at, run.created_at)
    ));
    blocks.push(format!(
        "<updated_at>{}</updated_at>",
        format_workflow_run_instant(run.generated_at, run.updated_at)
    ));
    blocks
}

/// `pendingQuestionBlocks(run)`.
fn pending_question_blocks(run: &GetWorkflowRunOutput) -> Vec<String> {
    if !run.health.pending_questions_known {
        return vec![format!(
            "<pending_questions>{PENDING_QUESTIONS_UNKNOWN}</pending_questions>"
        )];
    }
    let questions = run.pending_questions.as_deref().unwrap_or_default();
    if questions.is_empty() {
        return Vec::new();
    }
    let rendered: Vec<String> = questions
        .iter()
        .map(|question| {
            let who = question.actor_name.as_deref().unwrap_or(&question.actor);
            let asked = match format_relative_age(run.generated_at, Some(question.asked_at)) {
                None => format!(
                    "asked at {}",
                    format_workflow_run_timestamp(question.asked_at)
                ),
                Some(age) => format!("asked {age}"),
            };
            let mut lines = vec![
                format!(
                    "[{}] {} {asked}",
                    escape_workflow_run_text(&question.qid),
                    escape_workflow_run_text(who)
                ),
                escape_workflow_run_text(&question.question),
            ];
            if let Some(context) = &question.context {
                lines.push(format!("context: {}", escape_workflow_run_text(context)));
            }
            lines.join("\n")
        })
        .collect();
    vec![format!(
        "<pending_questions>\n{}\n\n{PENDING_QUESTIONS_INSTRUCTION}\n</pending_questions>",
        rendered.join("\n\n")
    )]
}

/// `holeBlocks(run)`.
fn hole_blocks(run: &GetWorkflowRunOutput) -> Vec<String> {
    let holes = run.holes.as_deref().unwrap_or_default();
    if holes.is_empty() {
        return Vec::new();
    }
    let rendered: Vec<String> = holes
        .iter()
        .map(|hole| {
            let head = format!(
                "[{}] \"{}\": {}",
                escape_workflow_run_text(&hole.site_id),
                escape_workflow_run_text(&hole.name),
                escape_workflow_run_text(&hole.type_)
            );
            if wire(&hole.state) == "waiting" {
                let age = match format_relative_age(run.generated_at, hole.since) {
                    None => String::new(),
                    Some(age) => format!(" {}", strip_ago(&age)),
                };
                return format!("{head} \u{2014} waiting{age}");
            }
            let age = match format_relative_age(run.generated_at, hole.filled_at) {
                None => String::new(),
                Some(age) => format!(" {age}"),
            };
            let by = match &hole.filled_by {
                None => String::new(),
                Some(by) => format!(" by {}", escape_workflow_run_text(by)),
            };
            format!("{head} \u{2014} filled{age}{by}")
        })
        .collect();
    let waiting = holes
        .iter()
        .filter(|hole| wire(&hole.state) == "waiting")
        .count();
    let instruction = if waiting == 0 {
        "Every hole above has been filled; its body is part of the run's script now (see <amendable> to change it).".to_string()
    } else {
        format!(
            "Each waiting hole parks one branch of the script until you supply its body, and nothing times out on its behalf. Read the run's draft for context, write only the statements of the hole's function returning its type, and call FillWorkflowHole with run_id=\"{}\" and the hole id in brackets as hole_id. The rest of the run keeps running meanwhile.",
            escape_workflow_run_text(&run.run_id)
        )
    };
    vec![format!(
        "<holes>\n{}\n\n{instruction}\n</holes>",
        rendered.join("\n")
    )]
}

/// `usageBlock(run)`.
fn usage_block(run: &GetWorkflowRunOutput) -> String {
    let usage = &run.usage;
    format!(
        "<usage>spent_tokens={} nodes_observed={} nodes_running={} nodes_completed={} nodes_failed={}</usage>",
        number(usage.spent_tokens),
        number(usage.nodes_observed),
        number(usage.nodes_running),
        number(usage.nodes_completed),
        number(usage.nodes_failed)
    )
}

/// `outcomeBlocks(run)`.
fn outcome_blocks(run: &GetWorkflowRunOutput) -> Vec<String> {
    let mut blocks = Vec::new();
    if let Some(result) = &run.result {
        blocks.push(format!("<result>\n{result}\n</result>"));
    }
    if let Some(error) = &run.error {
        let body = if error.provider_stop.is_none() {
            escape_workflow_run_text(&error.message)
        } else {
            let port_error: Option<DynamicWorkflowRunError> = serde_json::to_value(error)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok());
            match port_error {
                Some(port_error) => format!(
                    "\n{}\n",
                    format_workflow_provider_stop_error(&port_error, &run.run_id)
                ),
                None => escape_workflow_run_text(&error.message),
            }
        };
        blocks.push(format!(
            "<error {}>{body}</error>",
            workflow_run_attribute("code", WorkflowRunAttributeValue::Text(&error.code))
        ));
    }
    if let Some(artifacts) = run.artifacts.as_ref().filter(|list| !list.is_empty()) {
        let lines: Vec<String> = artifacts
            .iter()
            .map(|artifact| {
                escape_workflow_run_text(&format_published_artifact_line(
                    &PublishedArtifactSummary {
                        id: artifact.id.clone(),
                        kind: wire(&artifact.kind),
                        version: artifact.version,
                        title: artifact.title.clone(),
                        content_type: artifact.content_type.clone(),
                        bytes: artifact.bytes,
                        item_count: Some(artifact.item_count),
                        primary: artifact.primary.is_some(),
                        description: None,
                    },
                ))
            })
            .collect();
        blocks.push(format!(
            "<artifacts count=\"{}\">\n{}\n</artifacts>",
            artifacts.len(),
            lines.join("\n")
        ));
    }
    blocks
}

/// `routingBlocks(run)`.
fn routing_blocks(run: &GetWorkflowRunOutput) -> Vec<String> {
    let mut blocks = Vec::new();
    if run.stop_reason == Some(WorkflowRunStopReason::Superseded) {
        let successor = match &run.superseded_by {
            None => "its successor".to_string(),
            Some(by) => format!("run {}", escape_workflow_run_text(by)),
        };
        blocks.push(format!(
            "<superseded>This run was stopped by an AmendWorkflow and superseded by {successor}, which owns its unfinished work. Do not resume it (ResumeWorkflowRun will refuse) and do not amend it again; read or amend {successor} instead.</superseded>"
        ));
        return blocks;
    }
    if is_workflow_run_resumable_output(run) {
        blocks.push(format_resumable_hint(run));
    }
    blocks.push(format_amendable_hint(run));
    blocks
}

/// `formatResumableHint(run)`.
fn format_resumable_hint(run: &GetWorkflowRunOutput) -> String {
    let reason_sentence = match run.stop_reason {
        Some(WorkflowRunStopReason::User) => {
            " This run was stopped on purpose by the user: resume it only when the user asks."
        }
        Some(WorkflowRunStopReason::Model) => {
            " You stopped this run yourself with TaskStop: resume it unchanged only if that is what the user wants. If you stopped it to fix the script, do not wait \u{2014} amend it now, see <amendable>."
        }
        Some(WorkflowRunStopReason::Provider) => {
            " A provider-side error stopped it: resolve the cause named in <error> with the user before resuming, or it will stop again the same way."
        }
        _ => "",
    };
    format!(
        "<resumable>This run can be continued with ResumeWorkflowRun \u{2014} it will resume under the same run ID, replaying finished steps and re-dispatching the unfinished ones.{reason_sentence} The script must be byte-for-byte the one this run was started with; to change it, see <amendable>.</resumable>"
    )
}

/// `formatAmendableHint(run)`.
fn format_amendable_hint(run: &GetWorkflowRunOutput) -> String {
    let script_sentence = match &run.script_path {
        None => String::new(),
        Some(path) => {
            let path = escape_workflow_run_text(path);
            format!(
                " Its script is at {path}: edit that file in place and pass `path: \"{path}\"` to AmendWorkflow instead of a script."
            )
        }
    };
    let run_id = escape_workflow_run_text(&run.run_id);
    if run.status == WorkflowRunLifecycleStatus::Running && run.health.stalled_since.is_none() {
        return format!(
            "<amendable>AmendWorkflow with run_id \"{run_id}\" supersedes this run with a revised script and imports its finished work as cache.{script_sentence}</amendable>"
        );
    }
    let tail = match run.status {
        WorkflowRunLifecycleStatus::Errored => {
            "This is the highest-value case for it: the script itself failed, so fix the script and re-run \u{2014} every step that already succeeded is imported instead of being paid for a second time. Do NOT rewrite from scratch."
        }
        WorkflowRunLifecycleStatus::Completed => {
            "Use it to extend or refine a finished workflow \u{2014} added steps run live, unchanged ones cost nothing."
        }
        WorkflowRunLifecycleStatus::Stopped => {
            "Use it when the script or a setting needs to change; use ResumeWorkflowRun to continue it unchanged. A run stopped because its script was wrong is amended now, not after the user asks: the cache holds everything that settled before the stop, and waiting buys nothing."
        }
        _ => {
            "It is still running: if the script is visibly wrong, amend it now \u{2014} AmendWorkflow stops this run, imports everything that settled so far, and starts the revision in one call. Do not TaskStop it first and do not wait for it to finish."
        }
    };
    let body = [
        format!(
            "This run can be superseded by a revised script: call AmendWorkflow with `run_id: \"{run_id}\"` and your new script."
        ),
        "That mints a NEW run and imports this one's finished work as a warm cache \u{2014} matched per named subagent along its conversation prefix \u{2014} so steps you did not change settle from cache at zero tokens and only the revised part runs live.".to_string(),
        "To change only its settings (max_concurrency, subagent_model, name), omit both `script` and `path`: the new run keeps this run's script.".to_string(),
        tail.to_string(),
    ]
    .join(" ");
    format!("<amendable>{body}{script_sentence}</amendable>")
}

/// `isWorkflowRunResumableOutput(run)`.
fn is_workflow_run_resumable_output(run: &GetWorkflowRunOutput) -> bool {
    run.status == WorkflowRunLifecycleStatus::Stopped
}
