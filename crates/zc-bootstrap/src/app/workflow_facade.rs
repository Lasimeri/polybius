//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workflow-facade.ts` (361 lines): the
//! workflows of the application, each activity a turn of a child runtime.
//!
//! The rows are in lanes/t23/headless_expert_probe.out (`/expert` through the program).
//!
//! Differences from the TypeScript:
//! - What the parent's runtime was assembled from comes as one value
//!   ([`CreateWorkflowFacadeDeps::parent`]); `appOptions.onWorkflowEvent` is a member of its own,
//!   which the factory fills from the options.
//! - `onToolExecResource` of the execution adapter has no counterpart in the port.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::exec::node_execution_adapter::create_node_execution_adapter;
use zc_adapters::fs::index::{NodeFileSystemAdapter, NodeFileSystemAdapterOptions};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_adapters::network::subprocess_env::NetworkEgressEnvPolicy;
use zc_adapters::workflow::index::{
    NodeWorkflowDefinitionStoreOptions, NodeWorkflowStoreOptions,
    create_node_workflow_definition_store, create_node_workflow_store,
};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::session_port::{CollaborationMode, SessionEventSink};
use zc_contracts::interfaces::session_store_port::{SessionTaskType, SyntheticUserMessageSource};
use zc_contracts::interfaces::shared::{SessionId, create_session_id};
use zc_contracts::model::model::ModelSelection;
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
};
use zc_contracts::workflow::index::{
    WorkflowDefinition, WorkflowDefinitionStorePort, WorkflowRunListItem,
    WorkflowStoreListRunsOptions, WorkflowStorePort,
};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::helpers::child_client_ports::ChildClientPortsContext;
use zc_core::runtime::internal_methods::{
    AgentRuntimeConfigUpdate, AgentRuntimeCoreMethods, EnsureSessionPersistedOptions,
};
use zc_core::runtime::internal_turn_methods::AgentRuntimeTurnMethods;
use zc_core::runtime::methods::config::on_runtime::create_child_client_ports;
use zc_core::runtime::types::{ExecuteTurnOptions, ExecuteTurnOptionsBase, RuntimeError};
use zc_core::workflow::definition::create_expert_workflow_definition;
use zc_core::workflow::expert::runtime::ExpertWorkflowRuntime;
use zc_core::workflow::expert::types::{
    ExpertWorkflowAgentRunInput, ExpertWorkflowAgentRunResult, ExpertWorkflowAgentRunner,
    ExpertWorkflowChildSessionStartedEvent, ExpertWorkflowRuntimeDeps,
};
use zc_core::workflow::scheduler::types::{
    SessionEventSink as ActivityEventSink, WorkflowEventSink,
};

use super::create_app::{CreateAgentRuntimeInput, assemble_agent_runtime_deps};
use super::types::{PrepareUserExecutionBoundary, PromptBoundaryOptions};
use super::workflow_methods::{
    WorkflowFacade, WorkflowMethodsDeps, WorkflowOptions, WorkflowStartInput,
    create_workflow_methods,
};
use crate::skill_command_overrides::collect_disabled_paths;

/// `CreateWorkflowFacadeDeps`.
pub struct CreateWorkflowFacadeDeps {
    /// `cliStorageRoot`.
    pub cli_storage_root: String,
    /// `appOptions.onWorkflowEvent`.
    pub on_workflow_event: Option<WorkflowEventSink>,
    /// What the parent's runtime was assembled from: `appOptions`, `configResult`,
    /// `runtimeConfig`, `sessionId`, `sessionStore`, `traceContext`, the ports, the model factory.
    pub parent: CreateAgentRuntimeInput,
    /// `prepareUserExecutionBoundary`.
    pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
    /// `runtime`.
    pub runtime: Arc<AgentRuntime>,
    /// `storageRoot`.
    pub storage_root: String,
    /// `workingDirectory`.
    pub working_directory: String,
}

/// `createWorkflowFacade(deps)`.
pub fn create_workflow_facade(deps: CreateWorkflowFacadeDeps) -> WorkflowFacade {
    let root_dir = Some(format!("{}/workflows", deps.cli_storage_root));
    create_workflow_methods(Arc::new(Workflows {
        store: Arc::new(create_node_workflow_store(NodeWorkflowStoreOptions {
            root_dir: root_dir.clone(),
        })),
        definitions: Arc::new(create_node_workflow_definition_store(
            NodeWorkflowDefinitionStoreOptions {
                root_dir,
                ..NodeWorkflowDefinitionStoreOptions::default()
            },
        )),
        built_in: create_expert_workflow_definition(),
        runtimes: Mutex::new(HashMap::new()),
        deps: Arc::new(deps),
    }))
}

/// `providerId/modelId`.
fn model_name(selection: Option<ModelSelection>) -> Option<String> {
    selection.map(|selection| format!("{}/{}", selection.provider_id, selection.model_id))
}

struct EventSink(ActivityEventSink);

impl SessionEventSink for EventSink {
    fn on_session_event(&self, event: &SessionEvent) {
        (self.0)(event);
    }
}

/// `workflowAgentRunner`: each activity is one turn of a runtime of its own.
struct WorkflowAgentRunner {
    built_in_kind: String,
    deps: Arc<CreateWorkflowFacadeDeps>,
}

impl ExpertWorkflowAgentRunner for WorkflowAgentRunner {
    fn run(
        &self,
        request: ExpertWorkflowAgentRunInput,
    ) -> Result<ExpertWorkflowAgentRunResult, RuntimeError> {
        let deps = &self.deps;
        (deps.prepare_user_execution_boundary)(Some(&PromptBoundaryOptions {
            abort_signal: None,
            trace_context: request.trace_context.clone(),
        }))?;
        let workflow_kind = request
            .workflow_kind
            .unwrap_or_else(|| self.built_in_kind.clone());
        let child_session_id =
            create_session_id(Some(&format!("workflow_{}", request.activity_id)));
        let parent_trace = request.trace_context.as_ref();
        let attributes = [
            ("parentSessionId", deps.parent.session_id.to_string()),
            ("workflowActivityId", request.activity_id),
            ("workflowKind", workflow_kind.clone()),
            ("workflowPhase", request.phase),
            ("workflowRunId", request.run_id),
        ];
        let child_trace_context = create_child_trace_context(
            parent_trace.unwrap_or(&deps.parent.trace_context),
            CreateChildTraceContextOptions {
                attributes: Some(
                    attributes
                        .into_iter()
                        .map(|(name, value)| (name.to_string(), json!(value)))
                        .collect(),
                ),
                session_id: Some(child_session_id.clone()),
                ..CreateChildTraceContextOptions::default()
            },
        );
        if let Some(started) = &request.on_child_session_started {
            started(&ExpertWorkflowChildSessionStartedEvent {
                model: model_name(deps.runtime.get_session_model_selection()),
                session_id: child_session_id.to_string(),
                trace_id: Some(child_trace_context.trace_id.to_string()),
                turn_id: None,
            })?;
        }
        let child = create_workflow_child_runtime(
            deps,
            &child_session_id,
            &child_trace_context,
            &workflow_kind,
        )?;
        let unsubscribe = request
            .on_event
            .map(|on_event| child.subscribe_events(Arc::new(EventSink(on_event))));
        let result = AgentRuntimeTurnMethods::execute_turn(
            child.as_ref(),
            &request.prompt,
            None,
            Some(ExecuteTurnOptions {
                base: ExecuteTurnOptionsBase {
                    abort_signal: request.abort_signal,
                    input_source: Some(SyntheticUserMessageSource::Subagent),
                    trace_context: Some(child_trace_context),
                    ..ExecuteTurnOptionsBase::default()
                },
                ..ExecuteTurnOptions::default()
            }),
        );
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe();
        }
        let result = result?;
        Ok(ExpertWorkflowAgentRunResult {
            model: model_name(child.get_session_model_selection()),
            response: result.response,
            session_id: child_session_id.to_string(),
            trace_id: Some(result.trace_id.to_string()),
            turn_id: Some(result.turn_id.to_string()),
        })
    }
}

/// The closures of `createWorkflowFacade`.
struct Workflows {
    store: Arc<dyn WorkflowStorePort>,
    definitions: Arc<dyn WorkflowDefinitionStorePort>,
    built_in: WorkflowDefinition,
    /// `workflowRuntimeCache`.
    runtimes: Mutex<HashMap<String, Arc<ExpertWorkflowRuntime>>>,
    deps: Arc<CreateWorkflowFacadeDeps>,
}

impl Workflows {
    /// `resolveWorkflowDefinition(input?)`.
    fn definition(
        &self,
        definition_id: Option<&str>,
        workflow_kind: Option<&str>,
    ) -> Result<WorkflowDefinition, RuntimeError> {
        let requested_kind = workflow_kind.unwrap_or(&self.built_in.kind);
        let requested_id = definition_id.filter(|id| !id.is_empty());
        if requested_id.is_none() && requested_kind == self.built_in.kind {
            return Ok(self.built_in.clone());
        }
        let lookup_id = definition_id.unwrap_or(requested_kind);
        let found = self
            .definitions
            .read_definition(lookup_id, &Default::default())?;
        let Some(definition) = found else {
            return Err(RuntimeError::new(format!(
                "Workflow definition not found: {lookup_id}"
            )));
        };
        match workflow_kind {
            Some(kind) if !kind.is_empty() && kind != definition.kind => {
                Err(RuntimeError::new(format!(
                    "Workflow definition {} has kind {}, expected {kind}",
                    definition.definition_id, definition.kind
                )))
            }
            _ => Ok(definition),
        }
    }

    /// `workflowRuntimeForDefinition(definition)`: one runtime for each version of a definition.
    fn runtime_for(
        &self,
        definition: WorkflowDefinition,
    ) -> Result<Arc<ExpertWorkflowRuntime>, RuntimeError> {
        let key = format!(
            "{}:{}:{}",
            definition.definition_id, definition.definition_version, definition.kind
        );
        let mut runtimes = self.runtimes.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = runtimes.get(&key) {
            return Ok(cached.clone());
        }
        let runtime = Arc::new(ExpertWorkflowRuntime::new(ExpertWorkflowRuntimeDeps {
            agent_runner: Arc::new(WorkflowAgentRunner {
                built_in_kind: self.built_in.kind.clone(),
                deps: self.deps.clone(),
            }),
            create_activity_id: None,
            create_run_id: None,
            definition: Some(definition),
            now: None,
            on_workflow_event: self.deps.on_workflow_event.clone(),
            store: self.store.clone(),
        })?);
        runtimes.insert(key, runtime.clone());
        Ok(runtime)
    }
}

impl WorkflowMethodsDeps for Workflows {
    fn built_in_expert_workflow_definition(&self) -> &WorkflowDefinition {
        &self.built_in
    }

    fn create_start_input(
        &self,
        input: &WorkflowStartInput,
        default_kind: Option<&str>,
    ) -> Result<(WorkflowDefinition, Arc<ExpertWorkflowRuntime>), RuntimeError> {
        let kind = input.workflow_kind.as_deref().or(default_kind);
        let definition = self.definition(input.definition_id.as_deref(), kind)?;
        let workflow = self.runtime_for(definition.clone())?;
        Ok((definition, workflow))
    }

    fn list_workflow_runs(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
        let mut kind = options.workflow_kind.clone();
        let definition_id = options.definition_id.as_deref();
        if let Some(definition_id) = definition_id.filter(|id| !id.is_empty()) {
            kind = Some(self.definition(Some(definition_id), kind.as_deref())?.kind);
        }
        Ok(self.store.list_runs(
            &WorkflowStoreListRunsOptions {
                cwd: Some(self.deps.working_directory.clone()),
                kind,
                limit: options.limit,
            },
            &options.abort_signal.clone().unwrap_or_default(),
        )?)
    }

    fn prepare_user_execution_boundary(
        &self,
        options: &PromptBoundaryOptions,
    ) -> Result<(), RuntimeError> {
        (self.deps.prepare_user_execution_boundary)(Some(options))
    }

    fn persist_workflow_activity(
        &self,
        definition: &WorkflowDefinition,
        task: &str,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError> {
        // `workflowExternalActivityPrompt(definition, task)`.
        let prompt = if definition.kind == self.built_in.kind {
            format!("/expert {task}")
        } else {
            format!("/workflow {} {task}", definition.kind)
        };
        self.deps
            .runtime
            .ensure_session_persisted_for_external_activity(
                &prompt,
                Some(EnsureSessionPersistedOptions {
                    trace_context: Some(trace_context.clone()),
                }),
            )
    }

    fn session_id(&self) -> &SessionId {
        &self.deps.parent.session_id
    }

    fn switch_workflow_to_yolo(&self) -> Result<(), RuntimeError> {
        let runtime = &self.deps.runtime;
        if matches!(
            runtime.get_mode(),
            CollaborationMode::Yolo | CollaborationMode::Guarded
        ) {
            return Ok(());
        }
        runtime.update_config(AgentRuntimeConfigUpdate {
            mode: Some(CollaborationMode::Yolo),
            ..AgentRuntimeConfigUpdate::default()
        })
    }

    fn trace_context(&self) -> &TraceContext {
        &self.deps.parent.trace_context
    }

    fn workflow_runtime_for_lookup(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Arc<ExpertWorkflowRuntime>, RuntimeError> {
        if let Some(run_id) = options.run_id.as_deref().filter(|id| !id.is_empty()) {
            let signal = options.abort_signal.clone().unwrap_or_default();
            if let Some(snapshot) = self.store.read_run(run_id, &signal)? {
                let definition_id = snapshot.definition_id.as_deref();
                let built_in = snapshot.kind == self.built_in.kind
                    && definition_id.is_none_or(|id| id == self.built_in.definition_id);
                return self.runtime_for(if built_in {
                    self.built_in.clone()
                } else {
                    self.definition(definition_id, Some(&snapshot.kind))?
                });
            }
        }
        self.runtime_for(self.definition(
            options.definition_id.as_deref(),
            options.workflow_kind.as_deref(),
        )?)
    }

    fn working_directory(&self) -> &str {
        &self.deps.working_directory
    }
}

/// `createWorkflowChildRuntime(deps, options)`.
pub(super) fn create_workflow_child_runtime(
    deps: &CreateWorkflowFacadeDeps,
    child_session_id: &SessionId,
    child_trace_context: &TraceContext,
    workflow_kind: &str,
) -> Result<Arc<AgentRuntime>, RuntimeError> {
    let parent = &deps.parent;
    let options = &parent.options;
    let config = &parent.config_result.config;
    let network = &config.network;
    let agent_name = if workflow_kind == "expert" {
        "zcode-expert"
    } else {
        "zcode-workflow"
    };

    let mut runtime_config = parent.runtime_config.clone();
    runtime_config.agent_name = Some(agent_name.to_string());
    // A child is outside the contract of the guarded mode: it does not inherit approvals.
    runtime_config.mode = Some(CollaborationMode::Yolo);
    runtime_config.model_selection = deps.runtime.get_session_model_selection();
    // The parent's shell is settled with its first input, after the application was built.
    runtime_config.bash_shell_selection = deps.runtime.get_session_shell_selection();
    runtime_config.parent_session_id = Some(parent.session_id.clone());
    runtime_config.task_type = Some(SessionTaskType::WorkflowChild);
    runtime_config.working_directory = Some(deps.working_directory.clone());

    let mut child = parent.clone();
    child.session_id = child_session_id.clone();
    child.trace_context = child_trace_context.clone();
    child.options.event_store = None;
    child.options.browser_control_port = None;
    child.options.automation_port = None;
    child.session_mailbox_port = None;
    child.workflow_port = None;
    child.workspace_hook_admission = None;
    child.workspace_hook_snapshot = None;
    child.model_io_dir = None;
    child.extra_resolved_skill_roots = Vec::new();
    child.disabled_skill_paths = collect_disabled_paths(Some(&config.skill_overrides));
    child.execution_port = Some(match &options.execution_port {
        Some(port) => port.clone(),
        None => create_node_execution_adapter(NodeExecutionAdapterOptions {
            network: Some(NetworkEgressEnvPolicy {
                ca_cert_file: network.ca_cert_file.clone(),
                http_proxy: network.http_proxy.clone(),
                no_proxy: network.no_proxy.clone(),
            }),
            output_root_dir: Some(format!("{}/cli/exec", deps.storage_root)),
            bash_output_temp_dir: Some(std::env::temp_dir().to_string_lossy().into_owned()),
            process_env: Some(options.env.clone()),
            ..NodeExecutionAdapterOptions::default()
        }),
    });
    child.file_system_port = Some(options.file_system_port.clone().unwrap_or_else(|| {
        Arc::new(NodeFileSystemAdapter::new(
            NodeFileSystemAdapterOptions::default(),
        ))
    }));
    child.http_client_port = Some(options.http_client_port.clone().unwrap_or_else(|| {
        create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
            env: Some(options.env.clone()),
            timeout_ms: Some(network.timeout),
            proxy_url: network.http_proxy.clone(),
            no_proxy: network.no_proxy.clone(),
            ca_cert_file: network.ca_cert_file.clone(),
            ..NodeHttpClientAdapterOptions::default()
        })
    }));

    let ports = create_child_client_ports(
        &deps.runtime,
        ChildClientPortsContext {
            agent_id: child_session_id.to_string(),
            agent_type: agent_name.to_string(),
            child_session_id: child_session_id.clone(),
            description: format!("{workflow_kind} workflow agent"),
            parent_tool_call_id: None,
            parent_turn_id: child_trace_context.turn_id.clone(),
        },
    );
    let mut runtime_deps = assemble_agent_runtime_deps(&child);
    runtime_deps.permission_broker = ports.permission_broker;
    runtime_deps.provider_runtime_headers_port = ports.provider_runtime_headers_port;
    runtime_deps.is_remote_workspace = None;
    AgentRuntime::new(child_session_id.clone(), runtime_config, runtime_deps)
}
