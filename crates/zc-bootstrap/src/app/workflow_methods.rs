//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workflow-methods.ts` (291 lines): the
//! workflow functions of the application. Each function on "expert workflows" is the one on
//! workflows with the built-in expert definition as its default.
//!
//! Differences from the TypeScript:
//! - The functions the original takes as `CreateWorkflowMethodsDeps` are the trait
//!   [`WorkflowMethodsDeps`]; the option bags of the 15 functions are three structs.
//! - A function that waits for a run blocks.

use std::sync::Arc;

use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::{WorkflowDefinition, WorkflowEvent, WorkflowRunListItem};
use zc_core::runtime::types::RuntimeError;
use zc_core::workflow::expert::runtime::{ExpertWorkflowResumeOptions, ExpertWorkflowRuntime};
use zc_core::workflow::expert::types::{
    ExpertWorkflowCommandResult, ExpertWorkflowEventsOptions, ExpertWorkflowLookupOptions,
    ExpertWorkflowRetryOptions, ExpertWorkflowRunOptions,
};
use zc_core::workflow::scheduler::types::SessionEventSink;
use zc_rt::CancelToken;

use super::types::PromptBoundaryOptions;

/// Which run is meant, and what a run that goes on reports to.
#[derive(Clone, Default)]
pub struct WorkflowOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `definitionId`.
    pub definition_id: Option<String>,
    /// `runId`.
    pub run_id: Option<String>,
    /// `workflowKind`.
    pub workflow_kind: Option<String>,
    /// `onEvent`.
    pub on_event: Option<SessionEventSink>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `limit`, of the lists.
    pub limit: Option<i64>,
}

/// The options of `retryWorkflow`.
#[derive(Clone, Default)]
pub struct WorkflowRetryOptions {
    pub run: WorkflowOptions,
    /// `activityId`.
    pub activity_id: Option<String>,
    /// `nodeId`.
    pub node_id: Option<String>,
    /// `phase`.
    pub phase: Option<String>,
}

/// `{ definitionId?, task, workflowKind? }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkflowStartInput {
    /// `definitionId`.
    pub definition_id: Option<String>,
    /// `task`.
    pub task: String,
    /// `workflowKind`.
    pub workflow_kind: Option<String>,
}

/// `CreateWorkflowMethodsDeps`.
pub trait WorkflowMethodsDeps: Send + Sync {
    /// `builtInExpertWorkflowDefinition`.
    fn built_in_expert_workflow_definition(&self) -> &WorkflowDefinition;
    /// `createStartInput(input, defaultKind?)`.
    fn create_start_input(
        &self,
        input: &WorkflowStartInput,
        default_kind: Option<&str>,
    ) -> Result<(WorkflowDefinition, Arc<ExpertWorkflowRuntime>), RuntimeError>;
    /// `listWorkflowRuns(options?)`.
    fn list_workflow_runs(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError>;
    /// `prepareUserExecutionBoundary(options?)`.
    fn prepare_user_execution_boundary(
        &self,
        options: &PromptBoundaryOptions,
    ) -> Result<(), RuntimeError>;
    /// `persistWorkflowActivity(definition, task, traceContext)`.
    fn persist_workflow_activity(
        &self,
        definition: &WorkflowDefinition,
        task: &str,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `sessionId`.
    fn session_id(&self) -> &SessionId;
    /// `switchWorkflowToYolo()`.
    fn switch_workflow_to_yolo(&self) -> Result<(), RuntimeError>;
    /// `traceContext`.
    fn trace_context(&self) -> &TraceContext;
    /// `workflowRuntimeForLookup(input?)`: of the options, the signal, the definition, the run
    /// and the kind.
    fn workflow_runtime_for_lookup(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Arc<ExpertWorkflowRuntime>, RuntimeError>;
    /// `workingDirectory`.
    fn working_directory(&self) -> &str;
}

/// `WorkflowFacade`, made by `createWorkflowMethods(deps)`.
#[derive(Clone)]
pub struct WorkflowFacade {
    deps: Arc<dyn WorkflowMethodsDeps>,
}

/// `createWorkflowMethods(deps)`.
pub fn create_workflow_methods(deps: Arc<dyn WorkflowMethodsDeps>) -> WorkflowFacade {
    WorkflowFacade { deps }
}

type CommandResult = Result<ExpertWorkflowCommandResult, RuntimeError>;

impl WorkflowFacade {
    /// `expertWorkflowStatus(options?)`.
    pub fn expert_workflow_status(&self, options: &WorkflowOptions) -> CommandResult {
        self.workflow_status(&self.expert(options))
    }

    /// `workflowStatus(options?)`.
    pub fn workflow_status(&self, options: &WorkflowOptions) -> CommandResult {
        let workflow = self.deps.workflow_runtime_for_lookup(options)?;
        workflow.status(&self.lookup(options))
    }

    /// `retryWorkflow(options?)`.
    pub fn retry_workflow(&self, options: &WorkflowRetryOptions) -> CommandResult {
        self.prepare(&options.run)?;
        let workflow = self.deps.workflow_runtime_for_lookup(&options.run)?;
        workflow.retry(&ExpertWorkflowRetryOptions {
            lookup: self.lookup(&options.run),
            activity_id: options.activity_id.clone(),
            node_id: options.node_id.clone(),
            on_event: options.run.on_event.clone(),
            phase: options.phase.clone(),
            trace_context: Some(self.trace(&options.run)),
        })
    }

    /// `listExpertWorkflows(options?)`.
    pub fn list_expert_workflows(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
        self.deps.list_workflow_runs(&self.expert(options))
    }

    /// `listWorkflows(options?)`.
    pub fn list_workflows(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
        self.deps.list_workflow_runs(options)
    }

    /// `readExpertWorkflowEvents(options)`: the same as [`WorkflowFacade::read_workflow_events`],
    /// in the original too.
    pub fn read_expert_workflow_events(
        &self,
        run_id: &str,
        limit: Option<i64>,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkflowEvent>, RuntimeError> {
        self.read_workflow_events(run_id, limit, abort_signal)
    }

    /// `readWorkflowEvents(options)`.
    pub fn read_workflow_events(
        &self,
        run_id: &str,
        limit: Option<i64>,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkflowEvent>, RuntimeError> {
        let workflow = self.deps.workflow_runtime_for_lookup(&WorkflowOptions {
            abort_signal: abort_signal.cloned(),
            run_id: Some(run_id.to_string()),
            ..WorkflowOptions::default()
        })?;
        workflow.events(&ExpertWorkflowEventsOptions {
            abort_signal: abort_signal.cloned(),
            limit,
            run_id: run_id.to_string(),
        })
    }

    /// `resumeExpertWorkflow(options?)`.
    pub fn resume_expert_workflow(&self, options: &WorkflowOptions) -> CommandResult {
        self.resume_workflow(&self.expert(options))
    }

    /// `resumeWorkflow(options?)`.
    pub fn resume_workflow(&self, options: &WorkflowOptions) -> CommandResult {
        self.prepare(options)?;
        self.deps.switch_workflow_to_yolo()?;
        let workflow = self.deps.workflow_runtime_for_lookup(options)?;
        workflow.resume(&ExpertWorkflowResumeOptions {
            lookup: self.lookup(options),
            on_event: options.on_event.clone(),
            trace_context: Some(self.trace(options)),
        })
    }

    /// `stopExpertWorkflow(options?)`.
    pub fn stop_expert_workflow(&self, options: &WorkflowOptions) -> CommandResult {
        self.stop_workflow(&self.expert(options))
    }

    /// `stopWorkflow(options?)`.
    pub fn stop_workflow(&self, options: &WorkflowOptions) -> CommandResult {
        let workflow = self.deps.workflow_runtime_for_lookup(options)?;
        workflow.cancel(&self.lookup(options))
    }

    /// `runExpertWorkflowBackground(input, options?)`. The run gets the definition's id only when
    /// the input names one, unlike the three other ways to start.
    pub fn run_expert_workflow_background(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> CommandResult {
        let (workflow, start) = self.start(input, options, true)?;
        workflow.start_background(&ExpertWorkflowRunOptions {
            definition_id: input.definition_id.clone(),
            ..start
        })
    }

    /// `runWorkflowBackground(input, options?)`.
    pub fn run_workflow_background(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> CommandResult {
        let (workflow, start) = self.start(input, options, false)?;
        workflow.start_background(&start)
    }

    /// `runExpertWorkflow(input, options?)`.
    pub fn run_expert_workflow(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> CommandResult {
        let (workflow, start) = self.start(input, options, true)?;
        workflow.start(&start)
    }

    /// `runWorkflow(input, options?)`.
    pub fn run_workflow(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> CommandResult {
        let (workflow, start) = self.start(input, options, false)?;
        workflow.start(&start)
    }

    /// What every start does before the run: the boundary, the mode, the definition, and the
    /// session on disk.
    fn start(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
        expert: bool,
    ) -> Result<(Arc<ExpertWorkflowRuntime>, ExpertWorkflowRunOptions), RuntimeError> {
        self.prepare(options)?;
        self.deps.switch_workflow_to_yolo()?;
        let built_in = &self.deps.built_in_expert_workflow_definition().kind;
        let default_kind = expert.then_some(built_in.as_str());
        let (definition, workflow) = self.deps.create_start_input(input, default_kind)?;
        let trace_context = self.trace(options);
        self.deps
            .persist_workflow_activity(&definition, &input.task, &trace_context)?;
        let start = ExpertWorkflowRunOptions {
            abort_signal: options.abort_signal.clone(),
            cwd: self.deps.working_directory().to_string(),
            definition_id: Some(
                input
                    .definition_id
                    .clone()
                    .unwrap_or(definition.definition_id),
            ),
            on_event: options.on_event.clone(),
            session_id: Some(self.deps.session_id().to_string()),
            task: input.task.clone(),
            trace_context: Some(trace_context),
            workflow_kind: Some(input.workflow_kind.clone().unwrap_or(definition.kind)),
        };
        Ok((workflow, start))
    }

    /// `workflowKind: options?.workflowKind ?? builtInExpertWorkflowDefinition.kind`.
    fn expert(&self, options: &WorkflowOptions) -> WorkflowOptions {
        let built_in = &self.deps.built_in_expert_workflow_definition().kind;
        WorkflowOptions {
            workflow_kind: Some(
                options
                    .workflow_kind
                    .clone()
                    .unwrap_or_else(|| built_in.clone()),
            ),
            ..options.clone()
        }
    }

    fn lookup(&self, options: &WorkflowOptions) -> ExpertWorkflowLookupOptions {
        ExpertWorkflowLookupOptions {
            abort_signal: options.abort_signal.clone(),
            cwd: self.deps.working_directory().to_string(),
            definition_id: options.definition_id.clone(),
            run_id: options.run_id.clone(),
            workflow_kind: options.workflow_kind.clone(),
        }
    }

    fn prepare(&self, options: &WorkflowOptions) -> Result<(), RuntimeError> {
        self.deps
            .prepare_user_execution_boundary(&PromptBoundaryOptions {
                abort_signal: options.abort_signal.clone(),
                trace_context: options.trace_context.clone(),
            })
    }

    fn trace(&self, options: &WorkflowOptions) -> TraceContext {
        let given = options.trace_context.clone();
        given.unwrap_or_else(|| self.deps.trace_context().clone())
    }
}
