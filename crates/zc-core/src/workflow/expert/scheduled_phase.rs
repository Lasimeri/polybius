//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/scheduled-phase.ts` (140 lines).
//!
//! The scheduler's ports are the context's store calls; an absent signal is a token that never
//! fires (`WorkflowStorePort` takes `&CancelToken`). The object-literal runners are the structs
//! [`PhaseAgentRunner`] and [`PhasePlannerRunner`] over `ctx.agentRunner`.

use std::sync::Arc;

use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowArtifact, WorkflowEventType, WorkflowNodeStatus,
    WorkflowPhaseDefinition, WorkflowStorePort,
};
use zc_rt::CancelToken;

use super::ids::{executable_node_ids_for_phase, safe_artifact_name};
use super::parsers::planner_result::parse_workflow_planner_result;
use super::prompts::{build_scheduled_node_prompt, build_scheduled_phase_summary};
use super::runtime_context::{ExpertWorkflowRuntimeContext, PhasePatch};
use super::types::{
    ExpertWorkflowAgentRunInput, ExpertWorkflowAgentRunner, ExpertWorkflowRunOptions,
};
use crate::runtime::types::RuntimeError;
use crate::workflow::scheduler::events::EmitEventOptions;
use crate::workflow::scheduler::scheduler::WorkflowGraphScheduler;
use crate::workflow::scheduler::types::{
    BuildPromptInput, WorkflowGraphSchedulerActivityInput, WorkflowGraphSchedulerActivityResult,
    WorkflowGraphSchedulerDeps, WorkflowGraphSchedulerPlannerInput,
    WorkflowGraphSchedulerPlannerRunResult, WorkflowGraphSchedulerPlannerRunner,
    WorkflowGraphSchedulerRunOptions, WorkflowGraphSchedulerRunStatus,
    WorkflowGraphSchedulerRunner,
};

fn cancel_of(signal: Option<&CancelToken>) -> CancelToken {
    signal.cloned().unwrap_or_default()
}

/// The `runner` literal: the node's activity goes to `ctx.agentRunner`.
pub struct PhaseAgentRunner {
    pub agent_runner: Arc<dyn ExpertWorkflowAgentRunner>,
    pub workflow_kind: String,
}

impl WorkflowGraphSchedulerRunner for PhaseAgentRunner {
    fn run(
        &self,
        input: WorkflowGraphSchedulerActivityInput,
    ) -> Result<WorkflowGraphSchedulerActivityResult, RuntimeError> {
        self.agent_runner.run(ExpertWorkflowAgentRunInput {
            abort_signal: input.abort_signal,
            activity_id: input.activity_id,
            cwd: input.cwd,
            on_child_session_started: input.on_child_session_started,
            on_event: input.on_event,
            parent_session_id: input.parent_session_id,
            phase: input.phase,
            prompt: input.prompt,
            run_id: input.run_id,
            task: input.task,
            trace_context: input.trace_context,
            workflow_kind: Some(self.workflow_kind.clone()),
        })
    }
}

/// The `plannerRunner` literal: the planner's activity goes to `ctx.agentRunner` and its
/// response is parsed as a planner result of the phase.
pub struct PhasePlannerRunner {
    pub agent_runner: Arc<dyn ExpertWorkflowAgentRunner>,
    pub phase: String,
    pub workflow_kind: String,
}

impl WorkflowGraphSchedulerPlannerRunner for PhasePlannerRunner {
    fn run(
        &self,
        input: WorkflowGraphSchedulerPlannerInput,
    ) -> Result<WorkflowGraphSchedulerPlannerRunResult, RuntimeError> {
        let result = self.agent_runner.run(ExpertWorkflowAgentRunInput {
            abort_signal: input.abort_signal,
            activity_id: input.activity_id,
            cwd: input.cwd,
            on_child_session_started: input.on_child_session_started,
            on_event: input.on_event,
            parent_session_id: input.parent_session_id,
            phase: input.phase,
            prompt: input.prompt,
            run_id: input.run_id,
            task: input.task,
            trace_context: input.trace_context,
            workflow_kind: Some(self.workflow_kind.clone()),
        })?;
        let planner_result = parse_workflow_planner_result(&result.response, &self.phase)
            .map_err(|error| RuntimeError::new(error.message))?;
        Ok(WorkflowGraphSchedulerPlannerRunResult {
            result: planner_result,
            model: result.model,
            response: result.response,
            session_id: result.session_id,
            trace_id: result.trace_id,
            turn_id: result.turn_id,
        })
    }
}

/// The scheduler deps of `runScheduledPhase` over the context.
pub fn scheduled_phase_deps(
    ctx: &ExpertWorkflowRuntimeContext,
    definition: &WorkflowPhaseDefinition,
) -> WorkflowGraphSchedulerDeps {
    let store: Arc<dyn WorkflowStorePort> = ctx.store.clone();
    WorkflowGraphSchedulerDeps {
        append_event: {
            let store = store.clone();
            Arc::new(move |event, signal| store.append_event(event, &cancel_of(signal)))
        },
        append_graph_record: {
            let store = store.clone();
            Arc::new(move |run_id, record, signal| {
                store.append_graph_record(run_id, record, &cancel_of(signal))
            })
        },
        create_activity_id: ctx.create_activity_id.clone(),
        now: ctx.now.clone(),
        on_workflow_event: ctx.on_workflow_event.clone(),
        planner_runner: Some(Arc::new(PhasePlannerRunner {
            agent_runner: ctx.agent_runner.clone(),
            phase: definition.phase.clone(),
            workflow_kind: ctx.definition.kind.clone(),
        })),
        runner: Arc::new(PhaseAgentRunner {
            agent_runner: ctx.agent_runner.clone(),
            workflow_kind: ctx.definition.kind.clone(),
        }),
        write_artifact: {
            let store = store.clone();
            Arc::new(move |run_id, relative_path, content, signal| {
                store.write_artifact(run_id, relative_path, content, &cancel_of(signal))
            })
        },
        write_snapshot: {
            let store = store.clone();
            Arc::new(move |snapshot, signal| store.write_snapshot(snapshot, &cancel_of(signal)))
        },
    }
}

pub fn run_scheduled_phase(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    options: &ExpertWorkflowRunOptions,
) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
    let signal = options.abort_signal.as_ref();
    let cancel = cancel_of(signal);
    let active = ctx.update_phase(
        snapshot,
        &definition.phase,
        &PhasePatch {
            error: Some(None),
            started_at: Some(Some(ctx.timestamp())),
            status: Some(WorkflowNodeStatus::Active),
            ..PhasePatch::default()
        },
    );
    ctx.store.write_snapshot(&active, &cancel)?;
    ctx.append_event(
        &active.run_id,
        WorkflowEventType::PhaseStarted,
        EmitEventOptions {
            message: Some(format!("{} started.", definition.title)),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;

    let scheduler = WorkflowGraphScheduler::new(&scheduled_phase_deps(ctx, definition));
    let prompt_definition = definition.clone();
    let result = scheduler.run(&WorkflowGraphSchedulerRunOptions {
        abort_signal: options.abort_signal.clone(),
        artifact_directory: Some(format!(
            "artifacts/{}",
            safe_artifact_name(&definition.phase)
        )),
        build_prompt: Some(Arc::new(move |input: BuildPromptInput<'_>| {
            build_scheduled_node_prompt(input.snapshot, &prompt_definition, input.node)
        })),
        cwd: options.cwd.clone(),
        executable_node_ids: Some(executable_node_ids_for_phase(
            &active.graph,
            &definition.phase,
        )),
        on_event: options.on_event.clone(),
        parent_session_id: active.session_id.clone(),
        phase: definition.phase.clone(),
        snapshot: active.clone(),
        trace_context: options.trace_context.clone(),
    })?;

    if result.status != WorkflowGraphSchedulerRunStatus::Completed {
        return Err(RuntimeError::new(format!(
            "Workflow {} scheduler paused: {}",
            definition.phase,
            result.reason.as_str()
        )));
    }

    let summary = build_scheduled_phase_summary(&result.snapshot, &definition.phase);
    let artifact = ctx.store.write_artifact(
        &result.snapshot.run_id,
        &definition
            .artifact_path
            .clone()
            .unwrap_or_else(|| format!("artifacts/{}.md", definition.phase)),
        &summary,
        &cancel,
    )?;
    let phase_activity = result
        .snapshot
        .activities
        .iter()
        .rfind(|activity| {
            activity.phase == definition.phase && activity.status == WorkflowNodeStatus::Completed
        })
        .cloned();
    let completed = ctx.update_phase(
        &result.snapshot,
        &definition.phase,
        &PhasePatch {
            activity_id: Some(phase_activity.as_ref().map(|a| a.activity_id.clone())),
            artifact_path: Some(Some(artifact.relative_path.clone())),
            completed_at: Some(Some(ctx.timestamp())),
            session_id: Some(phase_activity.as_ref().and_then(|a| a.session_id.clone())),
            status: Some(WorkflowNodeStatus::Completed),
            trace_id: Some(phase_activity.as_ref().and_then(|a| a.trace_id.clone())),
            turn_id: Some(phase_activity.as_ref().and_then(|a| a.turn_id.clone())),
            ..PhasePatch::default()
        },
    );
    let with_artifact = ctx.add_artifact(
        &completed,
        &WorkflowArtifact {
            content_type: "text/markdown".to_string(),
            created_at: ctx.timestamp(),
            label: definition.title.clone(),
            path: artifact.relative_path.clone(),
            phase: Some(definition.phase.clone()),
        },
    );
    ctx.store.write_snapshot(&with_artifact, &cancel)?;
    ctx.append_graph_status(
        &with_artifact,
        &definition.phase,
        WorkflowNodeStatus::Completed,
        signal,
    )?;
    ctx.append_event(
        &with_artifact.run_id,
        WorkflowEventType::ArtifactWritten,
        EmitEventOptions {
            message: Some(format!("Artifact written: {}", artifact.relative_path)),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    ctx.append_event(
        &with_artifact.run_id,
        WorkflowEventType::PhaseCompleted,
        EmitEventOptions {
            message: Some(format!("{} completed.", definition.title)),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(with_artifact)
}
