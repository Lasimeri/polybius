//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/project-memory-agent.ts` (133
//! lines): the context snapshot, provider request and tool executor of the project memory agent
//! (Extraction and Dream).
//!
//! Deviations:
//! - `captureProjectMemoryAgentContext` returns a `Result`: `createRuntimeModel` and `getTools`
//!   throw in the original and return `Err` here.
//! - `causation` stays `None`: the runtime's agent telemetry is not ported (PORTING.md section
//!   7, telemetry).
//! - The header refresh of the wrapped model is created over the base model: the original
//!   passes the wrapped model itself, whose provider and model ids (all the refresh reads) are
//!   the base model's.
//! - `prepareProjectMemoryAgentRequest` returns a `Result` (`prepareRuntimeProviderRequest`
//!   throws what the ToolSearch mode resolution throws); its `.request` (`{ messages, tools,
//!   toolSearchEnabled }`, which the original passes on as a `ModelRequest`) is returned as
//!   that `ModelRequest`.
//! - The executor's `readFileState` is a copy of the snapshot in its own shared cell (the
//!   original's `new Map(context.readFileState)`).

use std::sync::{Arc, Mutex};

use serde_json::Value;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::model::index::ModelToolContract;
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelRequest};
use zc_contracts::telemetry::agent_execution::AgentTelemetryCausation;
use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelApiOperation};
use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::message_history::RuntimeMessageEntry;
use crate::permission::broker::create_deny_permission_broker;
use crate::permission::service::{PermissionService, default_permission_config};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_context_to_log_context;
use crate::runtime::helpers::runtime_provider_request_messages::{
    PrepareRuntimeProviderRequestInput, PreparedRuntimeProviderRequestBody,
    RuntimeProviderRequestHost, prepare_runtime_provider_request,
};
use crate::runtime::methods::config::on_runtime::{get_session_model_selection, get_tools};
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::runtime_model::{
    CreateRuntimeModelInput, create_runtime_model, with_model_invocation_context,
};
use crate::runtime::methods::session_shell_environment::get_session_shell_selection_from_config;
use crate::runtime::types::{MidConversationSystemConfig, RuntimeError};
use crate::tool::executor::create_tool_executor;
use crate::tool::executor::types::{ToolExecutor, ToolExecutorOptions};
use crate::tool::types::{ReadFileStateMap, ToolRuntimeScope};

/// `ProjectMemoryAgentContext`.
#[derive(Clone)]
pub struct ProjectMemoryAgentContext {
    /// `causation`.
    pub causation: Option<AgentTelemetryCausation>,
    /// `memoryRoot`.
    pub memory_root: String,
    /// `providerEntries`.
    pub provider_entries: Vec<RuntimeMessageEntry>,
    /// `midConversationSystem`.
    pub mid_conversation_system: Option<MidConversationSystemConfig>,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `operation`.
    pub operation: ModelApiOperation,
    /// `readFileState`.
    pub read_file_state: ReadFileStateMap,
    /// `tools`.
    pub tools: Vec<ModelToolContract>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `workingDirectory`.
    pub working_directory: String,
    /// `workspaceRoot`.
    pub workspace_root: String,
}

/// The input of `captureProjectMemoryAgentContext`.
pub struct CaptureProjectMemoryAgentContextInput {
    /// `memoryRoot`.
    pub memory_root: String,
    /// `model`: Extraction inherits the turn model that produced the work.
    pub model: Option<Arc<dyn Model>>,
    /// `operation`.
    pub operation: ModelApiOperation,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `captureProjectMemoryAgentContext`.
pub fn capture_project_memory_agent_context(
    runtime: &AgentRuntime,
    input: CaptureProjectMemoryAgentContextInput,
) -> Result<ProjectMemoryAgentContext, RuntimeError> {
    let base_model = match input.model {
        Some(model) => model,
        None => create_runtime_model(
            runtime,
            CreateRuntimeModelInput {
                selection: get_session_model_selection(runtime),
                request_dependencies: None,
                scope: None,
                retry_budget: None,
            },
        )?,
    };
    let weak = runtime.weak();
    let operation = input.operation;
    let trace_context = input.trace_context.clone();
    let refresh_model = Arc::clone(&base_model);
    // Extraction consumes the transcript; its own requests are not written back to the same
    // model-io directory, so that the background chain takes no rollout slot and does not feed
    // back into later Extractions.
    let model = with_model_invocation_context(
        base_model,
        Arc::new(move |request: &ModelRequest| {
            let mut metadata =
                match serde_json::to_value(trace_context_to_log_context(&trace_context)) {
                    Ok(Value::Object(map)) => map,
                    _ => serde_json::Map::new(),
                };
            metadata.insert(
                "querySource".into(),
                serde_json::to_value(operation).unwrap_or(Value::Null),
            );
            metadata.insert("skipTranscript".into(), Value::Bool(true));
            let refresh_runtime_headers_before_attempt = weak.upgrade().and_then(|runtime| {
                create_refresh_runtime_headers_before_model_attempt(
                    &runtime,
                    CreateRefreshRuntimeHeadersInput {
                        abort_signal: request.cancel.clone(),
                        model: refresh_model.as_ref(),
                        trace_context: trace_context.clone(),
                    },
                )
            });
            ModelInvocationContext {
                metadata: Some(metadata),
                model_call: Some(ModelApiCallObservation {
                    operation: Some(operation),
                    ..ModelApiCallObservation::default()
                }),
                refresh_runtime_headers_before_attempt,
                trace_context: Some(trace_context.clone()),
                ..ModelInvocationContext::default()
            }
        }),
    );
    // Memory's execution policy does not allow ToolSearch; history references are only
    // downgraded in this request's projection.
    let tools: Vec<ModelToolContract> = get_tools(runtime, Some(&model))?
        .into_iter()
        .filter(|tool| tool.name != "ToolSearch")
        .collect();
    let state = runtime.lock();
    let read_file_state = state
        .read_file_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    Ok(ProjectMemoryAgentContext {
        causation: None,
        memory_root: input.memory_root,
        // A shallow member snapshot consumed across the async boundary: entries are immutable
        // once inside the message history.
        provider_entries: state
            .message_history
            .borrow_read_only_runtime_entries()
            .to_vec(),
        mid_conversation_system: state.config.mid_conversation_system.clone(),
        model,
        operation: input.operation,
        read_file_state,
        tools,
        trace_context: input.trace_context,
        working_directory: state.working_directory.clone(),
        workspace_root: state.workspace_root.clone(),
    })
}

/// `prepareProjectMemoryAgentRequest`.
pub fn prepare_project_memory_agent_request(
    context: &ProjectMemoryAgentContext,
    prompt: &str,
) -> Result<ModelRequest, RuntimeError> {
    let PreparedRuntimeProviderRequestBody {
        messages,
        tools,
        tool_search_enabled,
    } = prepare_runtime_provider_request(
        &RuntimeProviderRequestHost {
            mid_conversation_system: context.mid_conversation_system.clone(),
            tool_search: None,
        },
        PrepareRuntimeProviderRequestInput {
            apply_cache_control: Some(true),
            entries: &context.provider_entries,
            model: context.model.as_ref(),
            prompt: Some(prompt.to_string()),
            tools: &context.tools,
            registry: None,
            skip_cache_write: None,
        },
    )?
    .request;
    Ok(ModelRequest {
        tool_search_enabled: Some(tool_search_enabled),
        messages,
        tools: Some(tools),
        response_json_schema: None,
        options: None,
        cancel: None,
    })
}

/// `createProjectMemoryAgentToolExecutor`.
pub fn create_project_memory_agent_tool_executor(
    runtime: &AgentRuntime,
    context: &ProjectMemoryAgentContext,
) -> Arc<dyn ToolExecutor> {
    let state = runtime.lock();
    let config = state.config.clone();
    let memory_root = context.memory_root.clone();
    let working_directory = context.working_directory.clone();
    let workspace_root = context.workspace_root.clone();
    let options = ToolExecutorOptions {
        agent_telemetry: None,
        agent_telemetry_actor_kind: None,
        registry: state.registry.clone(),
        permission_service: Arc::new(PermissionService::new(default_permission_config())),
        permission_broker: Some(create_deny_permission_broker()),
        emit_event: Arc::new(|_| Ok(())),
        enqueue_background_task_notification: None,
        should_enqueue_background_task_notification: None,
        session_id: state.session_id.clone(),
        turn_id: None,
        default_timeout_ms: None,
        permission_timeout_ms: None,
        logger: None,
        background_task_control_port: None,
        execution_port: state.execution_port.clone(),
        // R-T18-15: the same configuration's lifecycle port.
        bash_background_lifecycle: config
            .bash_background_lifecycle
            .as_ref()
            .map(|port| port.0.clone()),
        browser_control_port: None,
        browser_documentation_root: None,
        file_system_port: state.file_system_port.clone(),
        http_client_port: None,
        image_processor_port: state.image_processor_port.clone(),
        pdf_document_port: state.pdf_document_port.clone(),
        model: Some(Arc::clone(&context.model)),
        embedded_search_backend: None,
        native_search_enhancements_enabled: None,
        // The host's switch (R-T18-7); the memory agent's executor reads the same config.
        embedded_search_branch_enabled: config.embedded_search_branch_enabled,
        skill_port: state.skill_port.clone(),
        subagent_port: None,
        coordinator_response_port: None,
        workflow_submit_port: None,
        workflow_escalate_port: None,
        artifact_store: state.artifact_store.clone(),
        automation_port: None,
        off_peak_port: None,
        topic_resource_port: None,
        session_store: state.session_store.clone(),
        session_mode_port: None,
        workflow_port: None,
        dynamic_workflow_run_port: None,
        dynamic_workflow_snippet_port: None,
        model_catalog_port: None,
        runtime_task_registry: None,
        // The memory agent inherits the main agent's completed reads; otherwise the provider
        // context says a file was read while the Edit boundary rejects the same file.
        read_file_state: Some(Arc::new(Mutex::new(context.read_file_state.clone()))),
        has_loaded_skill: None,
        subagent_background_bash_max_ms: None,
        bash_shell_selection: None,
        get_bash_shell_selection: Some(Arc::new(move || {
            get_session_shell_selection_from_config(&config).cloned()
        })),
        working_directory: None,
        workspace_root: None,
        workspace_identity: None,
        remote_session_id: None,
        client_mode: None,
        delivery_kind: None,
        runtime_scope: Some(ToolRuntimeScope::Main),
        get_working_directory: Some(Arc::new(move || working_directory.clone())),
        set_working_directory: None,
        get_workspace_root: Some(Arc::new(move || workspace_root.clone())),
        get_memory_root: Some(Arc::new(move || Some(memory_root.clone()))),
        trace_context: Some(context.trace_context.clone()),
        mode: None,
        get_mode: Some(Arc::new(|| CollaborationMode::Yolo)),
        max_concurrency: state
            .config
            .tool_concurrency
            .as_ref()
            .and_then(|concurrency| concurrency.max_concurrency)
            .map(|max| max as usize),
        hook_runner: None,
    };
    drop(state);
    create_tool_executor(options)
}
