//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/critic-loop.ts` (234 lines).
//!
//! A thrown parser `Error` (`WorkflowError`) is `RuntimeError::new` with its text. A payload key
//! whose value is `undefined` (`severity` of a proposal without one) is left out, as JSON leaves
//! it out.

use serde_json::{Map, Value, json};
use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, OpRecordType, WorkflowCriticReopenProposal, WorkflowCriticVerdict,
    WorkflowEventType, WorkflowGraph, WorkflowGraphNodeKind, WorkflowGraphOpRecord,
    WorkflowGraphRecord, WorkflowNodeStatus, WorkflowPhaseBehavior, WorkflowPhaseDefinition,
    WorkflowPhaseSnapshot,
};
use zc_rt::CancelToken;

use super::ids::phase_node_id;
use super::parsers::critic::{dedupe_reopen_proposals, parse_critic_result};
use super::phase_runner::run_phase;
use super::runtime_context::{ExpertWorkflowRuntimeContext, PhasePatch};
use super::scheduled_phase::run_scheduled_phase;
use super::types::ExpertWorkflowRunOptions;
use crate::runtime::types::RuntimeError;
use crate::workflow::lifecycle::{ReopenWorkflowGraphNodeOptions, reopen_workflow_graph_node};
use crate::workflow::scheduler::events::EmitEventOptions;

fn object(entries: Vec<(&str, Value)>) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

/// A proposal as the original's payload holds it (`severity` left out when absent).
fn proposal_value(proposal: &WorkflowCriticReopenProposal) -> Value {
    serde_json::to_value(proposal).unwrap_or(Value::Null)
}

fn reopen_payload(
    iteration: i64,
    proposal: &WorkflowCriticReopenProposal,
    reopen_attempts: i64,
) -> Map<String, Value> {
    let mut payload = object(vec![
        ("iteration", json!(iteration)),
        ("reason", json!(proposal.reason)),
        ("reopenAttempts", json!(reopen_attempts)),
    ]);
    if let Some(severity) = proposal.severity {
        payload.insert("severity".to_string(), json!(severity));
    }
    payload
}

pub fn run_final_critic_loop(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    options: &ExpertWorkflowRunOptions,
) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
    let mut current = snapshot.clone();
    let Some(exec_definition) = ctx
        .definition
        .phases
        .iter()
        .find(|phase_definition| phase_definition.behavior == WorkflowPhaseBehavior::ScheduledGraph)
        .cloned()
    else {
        return Err(RuntimeError::new(format!(
            "{} definition is missing a scheduled graph phase",
            ctx.definition.title
        )));
    };
    let signal = options.abort_signal.as_ref();
    let cancel = signal.cloned().unwrap_or_default();

    let mut iteration: i64 = 1;
    while iteration <= current.strategy.final_critic.max_iterations {
        ctx.append_event(
            &current.run_id,
            WorkflowEventType::CriticStarted,
            EmitEventOptions {
                message: Some(format!("Final critic iteration {iteration} started.")),
                payload: Some(object(vec![("iteration", json!(iteration))])),
                phase: Some(definition.phase.clone()),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;

        let phase_run = run_phase(ctx, &current, definition, options)?;
        current = phase_run.snapshot;
        let critic = parse_critic_result(&phase_run.response)
            .map_err(|error| RuntimeError::new(error.message))?;

        if critic.verdict == WorkflowCriticVerdict::Pass {
            ctx.append_event(
                &current.run_id,
                WorkflowEventType::CriticPassed,
                EmitEventOptions {
                    message: Some(if critic.reasoning.is_empty() {
                        format!("Final critic iteration {iteration} passed.")
                    } else {
                        critic.reasoning.clone()
                    }),
                    payload: Some(object(vec![
                        ("acceptanceGaps", json!(critic.acceptance_gaps)),
                        ("iteration", json!(iteration)),
                    ])),
                    phase: Some(definition.phase.clone()),
                    signal: signal.cloned(),
                    ..EmitEventOptions::default()
                },
            )?;
            return Ok(current);
        }

        let reopen_proposals = dedupe_reopen_proposals(&critic.reopen_proposals);
        ctx.append_event(
            &current.run_id,
            WorkflowEventType::CriticFailed,
            EmitEventOptions {
                message: Some(if critic.reasoning.is_empty() {
                    format!("Final critic iteration {iteration} failed.")
                } else {
                    critic.reasoning.clone()
                }),
                payload: Some(object(vec![
                    ("acceptanceGaps", json!(critic.acceptance_gaps)),
                    ("iteration", json!(iteration)),
                    (
                        "reopenProposals",
                        Value::Array(reopen_proposals.iter().map(proposal_value).collect()),
                    ),
                ])),
                phase: Some(definition.phase.clone()),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;

        if reopen_proposals.is_empty() {
            return Ok(current);
        }

        let mut reopened_node_ids: Vec<String> = Vec::new();
        for proposal in &reopen_proposals {
            let Some((reopen_attempts, reopened)) = try_reopen_critic_node(
                ctx,
                &current,
                proposal,
                iteration,
                &definition.phase,
                signal,
            )?
            else {
                continue;
            };
            current = reopened;
            reopened_node_ids.push(proposal.node_id.clone());
            ctx.store.write_snapshot(&current, &cancel)?;
            append_graph_reopen(
                ctx,
                &current,
                proposal,
                iteration,
                reopen_attempts,
                &definition.phase,
                signal,
            )?;
            ctx.append_event(
                &current.run_id,
                WorkflowEventType::NodeReopened,
                EmitEventOptions {
                    message: Some(format!(
                        "Node reopened by final critic: {}",
                        proposal.node_id
                    )),
                    node_id: Some(proposal.node_id.clone()),
                    payload: Some(reopen_payload(iteration, proposal, reopen_attempts)),
                    phase: Some(definition.phase.clone()),
                    signal: signal.cloned(),
                },
            )?;
        }

        if reopened_node_ids.is_empty() {
            return Ok(current);
        }

        let retry_reason = format!(
            "Final critic reopened node(s): {}",
            reopened_node_ids.join(", ")
        );
        current = reset_phase_for_retry(ctx, &current, &exec_definition.phase, &retry_reason);
        current = reset_phase_for_retry(ctx, &current, &definition.phase, &retry_reason);
        ctx.store.write_snapshot(&current, &cancel)?;
        ctx.append_graph_status(
            &current,
            &exec_definition.phase,
            WorkflowNodeStatus::Pending,
            signal,
        )?;
        ctx.append_graph_status(
            &current,
            &definition.phase,
            WorkflowNodeStatus::Pending,
            signal,
        )?;
        current = run_scheduled_phase(ctx, &current, &exec_definition, options)?;
        iteration += 1;
    }

    current = ctx.update_phase(
        &current,
        &definition.phase,
        &PhasePatch {
            completed_at: Some(Some(ctx.timestamp())),
            error: Some(Some("Final critic iteration limit reached.".to_string())),
            status: Some(WorkflowNodeStatus::Failed),
            ..PhasePatch::default()
        },
    );
    ctx.store.write_snapshot(&current, &cancel)?;
    ctx.append_graph_status(
        &current,
        &definition.phase,
        WorkflowNodeStatus::Failed,
        signal,
    )?;
    ctx.append_event(
        &current.run_id,
        WorkflowEventType::CriticIterationLimitReached,
        EmitEventOptions {
            message: Some("Final critic iteration limit reached.".to_string()),
            payload: Some(object(vec![(
                "maxIterations",
                json!(current.strategy.final_critic.max_iterations),
            )])),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(current)
}

/// `tryReopenCriticNode`: `Ok(None)` is the original's `null`.
fn try_reopen_critic_node(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    proposal: &WorkflowCriticReopenProposal,
    iteration: i64,
    phase: &str,
    signal: Option<&CancelToken>,
) -> Result<Option<(i64, ExpertWorkflowRunSnapshot)>, RuntimeError> {
    match reopen_workflow_graph_node(
        snapshot,
        &ReopenWorkflowGraphNodeOptions {
            max_reopens: Some(2),
            node_id: proposal.node_id.clone(),
            reason: Some(proposal.reason.clone()),
            timestamp: ctx.timestamp(),
        },
    ) {
        Ok(result) => Ok(Some((result.reopen_attempts, result.snapshot))),
        Err(error) => {
            ctx.append_event(
                &snapshot.run_id,
                WorkflowEventType::CriticFailed,
                EmitEventOptions {
                    message: Some(format!(
                        "Critic reopen rejected for {}: {}",
                        proposal.node_id,
                        error.message()
                    )),
                    payload: Some(object(vec![
                        ("iteration", json!(iteration)),
                        ("nodeId", json!(proposal.node_id)),
                        ("reason", json!(proposal.reason)),
                        ("rejected", json!(true)),
                    ])),
                    phase: Some(phase.to_string()),
                    signal: signal.cloned(),
                    ..EmitEventOptions::default()
                },
            )?;
            Ok(None)
        }
    }
}

fn reset_phase_for_retry(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    phase: &str,
    reason: &str,
) -> ExpertWorkflowRunSnapshot {
    let target = phase_node_id(phase);
    let mut next = snapshot.clone();
    next.current_phase = Some(phase.to_string());
    next.graph = WorkflowGraph {
        collections: snapshot.graph.collections.clone(),
        edges: snapshot.graph.edges.clone(),
        nodes: snapshot
            .graph
            .nodes
            .iter()
            .map(|node| {
                if node.id == target && node.kind == WorkflowGraphNodeKind::Phase {
                    let mut reset = node.clone();
                    reset.error = Some(reason.to_string());
                    reset.status = WorkflowNodeStatus::Pending;
                    reset
                } else {
                    node.clone()
                }
            })
            .collect(),
    };
    next.phases = snapshot
        .phases
        .iter()
        .map(|item| {
            if item.phase != phase {
                return item.clone();
            }
            WorkflowPhaseSnapshot {
                artifact_path: None,
                activity_id: None,
                completed_at: None,
                error: Some(reason.to_string()),
                phase: phase.to_string(),
                session_id: None,
                started_at: None,
                status: WorkflowNodeStatus::Pending,
                trace_id: None,
                turn_id: None,
            }
        })
        .collect();
    next.updated_at = ctx.timestamp();
    next
}

fn append_graph_reopen(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    proposal: &WorkflowCriticReopenProposal,
    iteration: i64,
    reopen_attempts: i64,
    phase: &str,
    signal: Option<&CancelToken>,
) -> Result<(), RuntimeError> {
    let cancel = signal.cloned().unwrap_or_default();
    ctx.store.append_graph_record(
        &snapshot.run_id,
        &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
            collection_id: None,
            edge_ids: None,
            record_type: OpRecordType::Value,
            node_id: Some(proposal.node_id.clone()),
            node_ids: None,
            phase: Some(phase.to_string()),
            payload: Some(reopen_payload(iteration, proposal, reopen_attempts)),
            run_id: snapshot.run_id.clone(),
            status: Some(WorkflowNodeStatus::Pending),
            timestamp: ctx.timestamp(),
            type_: "reopen_node".to_string(),
        }),
        &cancel,
    )?;
    Ok(())
}
