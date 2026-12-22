//! Port of part of `apps/zcode-cli/packages/bootstrap/src/app/create-app.ts` (1,300 lines): the
//! construction of the agent runtime, `new AgentRuntime(sessionId, runtimeConfig, {...})`
//! (original lines 740 to 793), with the model factory of lines 561 to 570.
//!
//! The deps the original assembles above line 740 are the input
//! [`CreateAgentRuntimeInput`]; [`assemble_agent_runtime_deps`] maps them onto
//! `AgentRuntimeDeps` field by field in the original's order, and [`create_agent_runtime`]
//! constructs the runtime.
//!
//! Dep fields left `None` (with the reason at the field):
//! - `modelRequestAdmission`, `workflowPort`, `dynamicWorkflowRunPort`,
//!   `dynamicWorkflowSnippetPort`, `modelCatalogPort`: their builders are skeletons
//!   (app/workflow_concurrency_governor.rs, app/script_workflow_runtime.rs,
//!   app/dynamic_workflow_run_service.rs, app/dynamic_workflow_snippet_service.rs,
//!   app/model_catalog_port.rs).
//! - `offPeakPort`: docs/PORTING.md section 7.
//!
//! Not ported yet (original line ranges of `createZCodeApp`): 1 to 559 (imports, option
//! resolution, configuration, stores, ports, plugins, hooks, the model adapter), 571 to 739
//! (the workflow bridges), 794 to 1300 (startup completion and the app object).

use std::sync::Arc;

use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::context::index::{
    NodeContextSourceAdapterOptions, create_node_context_source_adapter,
};
use zc_adapters::skills::index::{NodeSkillAdapterOptions, create_node_skill_adapter};
use zc_adapters::skills::roots::SkillRootResolutionOptions;
use zc_contracts::events::in_memory_session_event_store::create_in_memory_session_event_store;
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::mcp_port::McpPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::skills::index::{SkillPort, SkillRoot};
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use zc_core::permission::service::PermissionService;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeDeps, RuntimeError, RuntimeModelFactory,
};
use zc_shared::remote_workspace_identity::is_remote_workspace_identity;

use super::types::ZCodeAppOptions;

/// The deps `createZCodeApp` has assembled when it constructs the runtime.
#[derive(Clone)]
pub struct CreateAgentRuntimeInput {
    /// `sessionId`.
    pub session_id: SessionId,
    /// `runtimeConfig` (from `resolveAppRuntimeConfig`).
    pub runtime_config: AgentRuntimeConfig,
    /// `options`.
    pub options: ZCodeAppOptions,
    /// `configResult`.
    pub config_result: Arc<ConfigResult>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// `workspaceHookRuntimeSecurity?.admission`.
    pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
    /// `workspaceHookRuntimeSecurity?.snapshot`.
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
    /// `fileSystemPort`.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// `httpClientPort`.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `modelFactory` (`providerModelRuntime.modelFactory`).
    pub model_factory: RuntimeModelFactory,
    /// `modelIoDir`.
    pub model_io_dir: Option<String>,
    /// `permissionService`.
    pub permission_service: Option<Arc<PermissionService>>,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// The home directory the default skill roots resolve against.
    pub home_directory: Option<String>,
    /// `pluginOutcome.skillRoots` followed by `bundledSkillRoots`.
    pub extra_resolved_skill_roots: Vec<SkillRoot>,
    /// The disabled skill paths: `collectDisabledPaths(configResult.config.skillOverrides)`
    /// and, when dynamic workflows are off, the dynamic workflow skill paths. Computed by the
    /// caller: skill_command_overrides.rs and app/bundled_skills.rs are not ported.
    pub disabled_skill_paths: Vec<String>,
}

/// The skill port of the runtime: the options' port or a Node skill adapter when skills are
/// enabled, nothing otherwise.
fn resolve_skill_port(input: &CreateAgentRuntimeInput) -> Option<Arc<dyn SkillPort>> {
    let config = &input.config_result.config;
    if !(config.features.skill && config.skills.enabled) {
        return None;
    }
    if let Some(skill_port) = &input.options.skill_port {
        return Some(skill_port.clone());
    }
    Some(Arc::new(create_node_skill_adapter(
        NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: input.home_directory.clone(),
                additional_directories: input.options.additional_directories.clone(),
                extra_roots: Some(config.skills.roots.clone()),
                extra_resolved_roots: Some(input.extra_resolved_skill_roots.clone()),
                ..Default::default()
            },
            disabled_paths: input.disabled_skill_paths.clone(),
        },
    )))
}

/// The `AgentRuntimeDeps` object of `new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn assemble_agent_runtime_deps(input: &CreateAgentRuntimeInput) -> AgentRuntimeDeps {
    let options = &input.options;
    let workspace_identity = input
        .runtime_config
        .memory
        .as_ref()
        .and_then(|memory| memory.workspace_identity.clone())
        .unwrap_or_default();
    AgentRuntimeDeps {
        get_agent_definitions: None,
        load_agent_definitions: None,
        agent_telemetry: None,
        agent_telemetry_causation: None,
        agent_telemetry_causation_mode: None,
        app_version: input.app_version.clone(),
        event_store: options
            .event_store
            .clone()
            .unwrap_or_else(|| Arc::new(create_in_memory_session_event_store(None))),
        session_store: input.session_store.clone(),
        session_mailbox_port: input.session_mailbox_port.clone(),
        model_factory: input.model_factory.clone(),
        resolve_effective_model_selection: options.resolve_effective_model_selection.clone(),
        model_io_dir: input.model_io_dir.clone(),
        provider_runtime_headers_port: options.provider_runtime_headers_port.clone(),
        permission_service: input.permission_service.clone(),
        permission_broker: options.permission_broker.clone(),
        tool_scheduler: None,
        tool_registry: None,
        tool_executor: None,
        hook_runner: None,
        workspace_hook_admission: input.workspace_hook_admission.clone(),
        workspace_hook_snapshot: input.workspace_hook_snapshot.clone(),
        execution_port: input.execution_port.clone(),
        browser_control_port: options.browser_control_port.clone(),
        file_system_port: input.file_system_port.clone(),
        http_client_port: input.http_client_port.clone(),
        image_processor_port: input.image_processor_port.clone(),
        pdf_document_port: input.pdf_document_port.clone(),
        skill_port: resolve_skill_port(input),
        mcp_port: input.mcp_port.clone(),
        subagent_port: None,
        coordinator_response_port: None,
        workflow_submit_port: None,
        workflow_submit_schema: None,
        workflow_escalate_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs
        // (getWorkflowConcurrencyGovernor().observer()); without it no admission gate.
        model_request_admission: None,
        // docs/PORTING.md section 7: the off-peak lifecycle callback is not ported.
        on_off_peak_lifecycle_event: None,
        // WAITS ON: crates/zc-bootstrap/src/app/script_workflow_runtime.rs
        // (createScriptWorkflowBridge(...).workflowPort); without it no workflow tools.
        workflow_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs
        // (createDynamicWorkflowRunService); without it CreateWorkflow keeps its diagnostic.
        dynamic_workflow_run_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_snippet_service.rs
        // (createDynamicWorkflowSnippetService); without it no workflow snippets.
        dynamic_workflow_snippet_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/model_catalog_port.rs (createModelCatalogPort);
        // without it model names in workflow runs are not resolved.
        model_catalog_port: None,
        runtime_task_registry: None,
        artifact_store: input.artifact_store.clone(),
        automation_port: options.automation_port.clone(),
        // docs/PORTING.md section 7: the off-peak port is an account feature, not ported.
        off_peak_port: None,
        topic_resource_port: None,
        context_source_port: Some(options.context_source_port.clone().unwrap_or_else(|| {
            Arc::new(create_node_context_source_adapter(
                NodeContextSourceAdapterOptions {
                    env: Some(options.env.clone()),
                },
            ))
        })),
        event_sink: options.event_sink.clone(),
        logger: input.logger.clone(),
        trace_context: Some(input.trace_context.clone()),
        context_builder: None,
        now: None,
        is_remote_workspace: Some(Arc::new(move || {
            is_remote_workspace_identity(&workspace_identity)
        })),
        memory_root: None,
    }
}

/// `runtime = new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn create_agent_runtime(
    input: &CreateAgentRuntimeInput,
) -> Result<Arc<AgentRuntime>, RuntimeError> {
    AgentRuntime::new(
        input.session_id.clone(),
        input.runtime_config.clone(),
        assemble_agent_runtime_deps(input),
    )
}

#[cfg(test)]
mod tests {
    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_core::runtime::types::RuntimeModelFactoryInput;
    use zc_shared::runtime_env::EnvRecord;

    use super::*;
    use crate::app::provider_registry_model_runtime::{
        ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
    };
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::runtime_config::{ResolveAppRuntimeConfigInput, resolve_app_runtime_config};
    use crate::model_config::{
        RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
    };
    use crate::model_factory::{CreateModelAdapterOptions, create_model_adapter};
    use crate::runtime_platform_headers::RuntimePlatformFacts;

    /// Configuration, registry, model factory and runtime, assembled the way `createZCodeApp`
    /// assembles them; nothing contacts the provider (no request is made).
    #[test]
    fn the_runtime_is_constructed_from_the_assembled_deps() {
        let options = options(true);
        let working_directory = scratch("create-app");
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(working_directory.clone()),
            home: scratch("create-app-home"),
            ..ConfigFactoryOptions::default()
        }));
        let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
            cli_storage_root: scratch("create-app-cli"),
            config_result: &config_result,
            options: &options,
            persisted_mode: None,
            built_in_mcp_servers: None,
            built_in_subagent_model_selection_overrides: None,
            plugin_hooks: None,
            plugin_mcp_servers: None,
            plugin_runtime_features: None,
            subagent_output_root_dir: scratch("create-app-subagents"),
            subagent_profiles: None,
            storage_root: None,
            working_directory: working_directory.clone(),
            workspace_identity: None,
        })
        .expect("the runtime config resolves");
        let env = EnvRecord::new();
        let execution_config = create_runtime_ai_sdk_model_execution_config(
            &env,
            &RuntimeExecutionConfigOptions {
                app_version: Some("0.0.0".into()),
                endpoint_routing_port: None,
                network: None,
                source_title: None,
                argv: Vec::new(),
                platform: RuntimePlatformFacts {
                    platform: "linux".into(),
                    arch: "x64".into(),
                    os_release: None,
                },
                locale: None,
                time_zone: None,
            },
        )
        .expect("the execution config builds");
        let adapter = create_model_adapter(CreateModelAdapterOptions {
            env: Some(env),
            logger: None,
            model_io_dir: None,
            model_io_full_retention_enabled: None,
            stream_idle_timeout_ms: None,
            status_sink: None,
            execution_config,
        });
        let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
            registry: options.provider_registry.clone(),
            model_adapter: Arc::new(adapter),
        });
        let model_factory = model_runtime.model_factory();
        let selection = resolved
            .runtime_config
            .model_selection
            .clone()
            .expect("the registry fallback selected a model");
        let before_start = model_factory(RuntimeModelFactoryInput {
            selection: selection.clone(),
            request_dependencies: None,
        });
        assert!(before_start.is_err(), "the factory refuses before start()");
        model_runtime.start();
        let model = model_factory(RuntimeModelFactoryInput {
            selection,
            request_dependencies: None,
        })
        .expect("the factory creates the model");
        assert_eq!(model.model_id().as_str(), "m1");
        let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
            session_id: "ses_t17".to_string(),
            runtime_config: resolved.runtime_config,
            options: options.clone(),
            config_result,
            session_store: None,
            session_mailbox_port: None,
            logger: None,
            execution_port: None,
            workspace_hook_admission: None,
            workspace_hook_snapshot: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            artifact_store: None,
            mcp_port: None,
            model_factory,
            model_io_dir: None,
            permission_service: None,
            app_version: Some("0.0.0".into()),
            trace_context: serde_json::from_value(serde_json::json!({"traceId": "trace_t17"}))
                .expect("a trace context"),
            home_directory: Some(scratch("create-app-home")),
            extra_resolved_skill_roots: Vec::new(),
            disabled_skill_paths: Vec::new(),
        });
        assert!(runtime.is_ok(), "the runtime constructs");
        model_runtime.dispose();
    }
}
