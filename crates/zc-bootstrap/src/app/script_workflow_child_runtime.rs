//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-runtime.ts` (300 lines):
//! the runtime of an agent that a workflow starts. Nothing in the program calls this file until
//! script_workflow_runtime.rs is ported.
//!
//! WHAT SUCH AN AGENT MAY DO is the original's, member by member (the rows are
//! `lanes/t23/script_workflow_child_runtime_probe.out`, 45 of the compiled original under node
//! 26.15.0; 24.14.0 is not measured):
//! - Its configuration has three layers. Below: the parent's, WITHOUT its system prompt. Over it
//!   the fixed members: the mode "yolo", no agents of its own, the task type "workflow_child", the
//!   workflow tools not on demand, the name, the limit of turns, the model, the parent's shell, the
//!   parent's session and the working directory. The caller's overrides come LAST, so one of them
//!   can replace any member, the mode too (a dynamic workflow's actor gets the mode of its run).
//! - The request's tools are the allow list. A request without tools CLEARS the parent's allow list;
//!   the parent's deny list is inherited.
//! - The permission service is the parent's. The ports that ask the client (the permission broker,
//!   the provider runtime headers) are made by the PARENT'S runtime alone: the client does not know
//!   the child's session, and a question under that session was never answered, so that the agent
//!   hung before its first model request.
//!
//! WHY THE ORIGINAL DOES IT SO, from its comments:
//! - The parent's prompt is taken out of the inherited layer instead of being covered later: the
//!   context builder refuses a prompt beside a workflow actor, and the parent's own prompt must not
//!   leak into an agent.
//! - The shell is the parent's initialized one, because the parent resolves it at its first input.
//! - An actor lives inside a run, so the workflow tools count as activated; inherited on demand,
//!   nothing in the child could activate them.
//! - The event store is the parent's: a store of the child's own left its transcript empty for
//!   every reader. The event sink only TELLS the parent, which appends nothing, so each event is
//!   stored once. It is installed at construction: the first event has the number 1, and a reader of
//!   unbroken numbers that never saw it waits for ever.
//! - The skill port carries the plugins' skill roots too: without them an agent did not see the
//!   skills of a plugin. The bundled roots stay out: they hold the workflow skill alone, and an
//!   agent starts no workflow.
//!
//! THREADS: the event sink runs on the thread of the child that emits the event, and calls the
//! parent there. This file has no lock; the parent takes its own and holds none while one of its
//! sinks runs (`on_runtime::notify_external_child_session_event`).
//!
//! DIFFERENCES:
//! - `runtimeConfig` is a getter, asked once for each agent, by the coordinator's ruling: a resume
//!   writes the session's workspace identity into the runtime's configuration in place, and the
//!   original's agents see it because they share the object (read, not probed).
//! - `processEnv` and `homeDirectory` are members of the dependencies: nothing here reads the
//!   process. The app's options always carry an environment in the port (types.rs), so the original's
//!   second choice, the process's, has no case: the context source, the execution adapter and the
//!   web fetch client take the options' environment, and the process's names the temporary directory
//!   alone.
//! - LOST: `onToolExecResource`; `NodeExecutionAdapterOptions` of zc-adapters takes no such callback
//!   (create_app.rs names the same loss for the parent).
//! - LOST where this file makes the execution adapter: the background Bash of such an agent. The
//!   original asks the adapter for it; the port's runtime is told by its configuration
//!   (`bash_background_lifecycle`), and no factory of the port makes one. Where the app's options
//!   hand in the execution port, the parent's is inherited.
//! - An override of none means "not named"; the original's explicit undefined, which would clear a
//!   member, cannot be said.
//! - The original never reads the `fileSystemPort` of its dependencies (line 251 takes the options'
//!   port or makes one): read, not probed. The member stands and is as unread here.
//! - The request's schema admits 1 to 200 turns; a negative number, which it refuses, would be 0.
//!
//! No type of this file has a debug text: they hold prompts and environments.

use std::sync::Arc;

use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::context::index::{
    NodeContextSourceAdapterOptions, create_node_context_source_adapter,
};
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::exec::node_execution_adapter::create_node_execution_adapter;
use zc_adapters::fs::index::{NodeFileSystemAdapterOptions, create_node_file_system_adapter};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_adapters::network::subprocess_env::NetworkEgressEnvPolicy;
use zc_adapters::skills::index::{NodeSkillAdapterOptions, create_node_skill_adapter};
use zc_adapters::skills::roots::SkillRootResolutionOptions;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::browser_control_port::{
    BrowserChildSessionInput, BrowserControlPort,
};
use zc_contracts::interfaces::context_source_port::ContextSourcePort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::mcp_port::McpPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::session_port::SessionEventSink;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::workflow_escalate_port::WorkflowEscalatePort;
use zc_contracts::interfaces::workflow_submit_port::WorkflowSubmitPort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::model::index::{JsonSchema, ModelRequestAdmission};
use zc_contracts::skills::index::{SkillPort, SkillRoot};
use zc_contracts::telemetry::agent_execution::{
    AgentExecutionTelemetryPort, AgentTelemetryCausationMode,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::script::WorkflowAgentCallInput;
use zc_core::permission::service::PermissionService;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::deps::join;
use zc_core::runtime::helpers::child_client_ports::ChildClientPortsContext;
use zc_core::runtime::methods::config::on_runtime;
use zc_core::runtime::methods::session_shell_environment::get_session_shell_selection;
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeDeps, RuntimeError, RuntimeModelFactory,
};
use zc_libs::node_os::tmpdir;
use zc_shared::runtime_env::EnvRecord;

use super::types::ZCodeAppOptions;
use crate::skill_command_overrides::collect_disabled_paths;

/// The name of an agent whose request names no type.
const DEFAULT_AGENT_NAME: &str = "zcode-workflow";

/// `ScriptWorkflowAgentRuntimeDeps`: what the parent's session hands to each of its workflows'
/// agents.
pub struct ScriptWorkflowAgentRuntimeDeps {
    /// Absent, the child produces no execution telemetry.
    pub agent_telemetry: Option<Arc<dyn AgentExecutionTelemetryPort>>,
    /// `appOptions`.
    pub app_options: ZCodeAppOptions,
    /// `appVersion`.
    pub app_version: String,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `configResult`.
    pub config_result: Arc<ConfigResult>,
    /// `contextSourcePort`.
    pub context_source_port: Option<Arc<dyn ContextSourcePort>>,
    /// `fileSystemPort`: read by nothing, as in the original.
    pub file_system_port: Arc<dyn FileSystemPort>,
    /// `httpClientPort`.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// `imageProcessorPort`.
    pub image_processor_port: Arc<dyn ImageProcessorPort>,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// `logger`.
    pub logger: Arc<dyn Logger>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// The parent session's factory: the child and the main turn make their models from one view of
    /// the registry.
    pub model_factory: RuntimeModelFactory,
    /// `permissionService`.
    pub permission_service: Arc<PermissionService>,
    /// The plugins' skill roots, the same as those of the parent's skill port; without the bundled
    /// roots.
    pub plugin_skill_roots: Vec<SkillRoot>,
    /// The parent's runtime.
    pub runtime: Arc<AgentRuntime>,
    /// Answers the parent's configuration as it is now: asked once for each agent that is made, on
    /// the thread that makes it.
    pub runtime_config: Arc<dyn Fn() -> AgentRuntimeConfig + Send + Sync>,
    /// The parent's session.
    pub session_id: SessionId,
    /// `sessionStore`.
    pub session_store: Arc<dyn SessionStorePort>,
    /// `storageRoot`.
    pub storage_root: String,
    /// `workingDirectory`.
    pub working_directory: String,
    /// The process's environment as it was handed to the program.
    pub process_env: EnvRecord,
    /// The user's home directory.
    pub home_directory: String,
}

/// The argument of [`create_script_workflow_agent_runtime`].
pub struct CreateScriptWorkflowAgentRuntimeInput<'a> {
    /// `childSessionId`.
    pub child_session_id: SessionId,
    /// `deps`.
    pub deps: &'a ScriptWorkflowAgentRuntimeDeps,
    /// `request`.
    pub request: &'a WorkflowAgentCallInput,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// Lies over every member of the child's configuration. An actor gets its deny list here: the
    /// request can name an allow list only.
    pub config_overrides: Option<&'a AgentRuntimeConfig>,
    /// Handed in, it registers the submit_result tool, the end of a typed question to an actor.
    pub workflow_submit_port: Option<Arc<dyn WorkflowSubmitPort>>,
    /// The typed declaration of submit_result; it means something beside the port alone.
    pub workflow_submit_schema: Option<JsonSchema>,
    /// Handed in, it registers the escalate tool, an actor's one way to ask for help.
    pub workflow_escalate_port: Option<Arc<dyn WorkflowEscalatePort>>,
    /// The gate of an actor's model requests; an agent of the `Workflow` tool gets none.
    pub model_request_admission: Option<Arc<dyn ModelRequestAdmission>>,
    /// The text that names the asking agent in a permission window; else the request's label.
    pub interaction_description: Option<String>,
    /// THE PARENT SESSION'S browser port. Handed in, the child gets the port derived from it, whose
    /// tabs are the child session's own. Only an actor gets it: its runtime closes the browser
    /// session at its end, the agent of the `Workflow` tool has no such close.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
}

/// `createScriptWorkflowAgentRuntime(input)`. `Err` where the request's model is not qualified by
/// its provider, and where the runtime's constructor fails.
pub fn create_script_workflow_agent_runtime(
    input: CreateScriptWorkflowAgentRuntimeInput<'_>,
) -> Result<Arc<AgentRuntime>, RuntimeError> {
    let deps = input.deps;
    let parent_config = (deps.runtime_config)();
    let config = configuration::child_runtime_config(
        &configuration::Parent {
            runtime_config: &parent_config,
            model_selection: on_runtime::get_session_model_selection(&deps.runtime),
            shell_selection: get_session_shell_selection(&deps.runtime),
            session_id: &deps.session_id,
            working_directory: &deps.working_directory,
            hands_in_execution_port: deps.app_options.execution_port.is_some(),
        },
        input.request,
        input.config_overrides,
    )?;
    let child_session_id = input.child_session_id.clone();
    AgentRuntime::new(child_session_id, config, child_runtime_deps(input))
}

/// The ports of the child: the third argument of the original's constructor call.
fn child_runtime_deps(input: CreateScriptWorkflowAgentRuntimeInput<'_>) -> AgentRuntimeDeps {
    let deps = input.deps;
    let options = &deps.app_options;
    let origin = interaction_origin(&input);
    let client_ports = on_runtime::create_child_client_ports(&deps.runtime, origin.clone());
    let browser_control_port = input.browser_control_port.map(|port| {
        port.for_child_session(&BrowserChildSessionInput {
            child_session_id: input.child_session_id.clone(),
            parent_session_id: deps.session_id.clone(),
            tab_owner: None,
        })
        .unwrap_or(port)
    });
    let workflow_submit_schema = input
        .workflow_submit_schema
        .filter(|_| input.workflow_submit_port.is_some());
    AgentRuntimeDeps {
        get_agent_definitions: None,
        load_agent_definitions: None,
        agent_telemetry: deps.agent_telemetry.clone(),
        agent_telemetry_causation: deps
            .agent_telemetry
            .as_ref()
            .and_then(|telemetry| telemetry.capture_causation()),
        // The child has a life of its own; a link keeps who started it.
        agent_telemetry_causation_mode: Some(AgentTelemetryCausationMode::LinkedRoot),
        app_version: Some(deps.app_version.clone()),
        event_store: on_runtime::get_session_event_store(&deps.runtime),
        session_store: Some(deps.session_store.clone()),
        session_mailbox_port: None,
        model_factory: deps.model_factory.clone(),
        resolve_effective_model_selection: options.resolve_effective_model_selection.clone(),
        model_io_dir: None,
        provider_runtime_headers_port: client_ports.provider_runtime_headers_port,
        permission_service: Some(deps.permission_service.clone()),
        permission_broker: client_ports.permission_broker,
        tool_scheduler: None,
        tool_registry: None,
        tool_executor: None,
        hook_runner: None,
        workspace_hook_admission: None,
        workspace_hook_snapshot: None,
        execution_port: Some(
            options
                .execution_port
                .clone()
                .unwrap_or_else(|| create_node_execution_adapter(execution_options(deps))),
        ),
        browser_control_port,
        file_system_port: Some(options.file_system_port.clone().unwrap_or_else(|| {
            Arc::new(create_node_file_system_adapter(
                NodeFileSystemAdapterOptions::default(),
            ))
        })),
        http_client_port: Some(
            deps.http_client_port
                .clone()
                .or_else(|| options.http_client_port.clone())
                .unwrap_or_else(|| {
                    create_node_web_fetch_http_client_adapter(web_fetch_options(deps))
                }),
        ),
        image_processor_port: Some(deps.image_processor_port.clone()),
        pdf_document_port: deps.pdf_document_port.clone(),
        skill_port: create_workflow_child_skill_port(deps),
        mcp_port: deps.mcp_port.clone(),
        subagent_port: None,
        coordinator_response_port: None,
        workflow_submit_port: input.workflow_submit_port,
        workflow_submit_schema,
        workflow_escalate_port: input.workflow_escalate_port,
        model_request_admission: input.model_request_admission,
        on_off_peak_lifecycle_event: None,
        workflow_port: None,
        dynamic_workflow_run_port: None,
        dynamic_workflow_snippet_port: None,
        model_catalog_port: None,
        runtime_task_registry: None,
        artifact_store: deps.artifact_store.clone(),
        automation_port: None,
        off_peak_port: None,
        topic_resource_port: None,
        context_source_port: Some(
            deps.context_source_port
                .clone()
                .or_else(|| options.context_source_port.clone())
                .unwrap_or_else(|| {
                    Arc::new(create_node_context_source_adapter(context_options(deps)))
                }),
        ),
        event_sink: Some(Arc::new(ParentNotice {
            parent: deps.runtime.clone(),
            child_session_id: input.child_session_id,
            trace_context: input.trace_context.clone(),
            origin,
        })),
        logger: Some(deps.logger.clone()),
        trace_context: Some(input.trace_context),
        context_builder: None,
        now: None,
        is_remote_workspace: None,
        memory_root: None,
    }
}

/// Who asks, when the child asks the client. An empty label or agent type counts as given.
fn interaction_origin(
    input: &CreateScriptWorkflowAgentRuntimeInput<'_>,
) -> ChildClientPortsContext {
    let opts = input.request.opts.as_ref();
    let agent_type = opts.and_then(|opts| opts.agent_type.clone());
    ChildClientPortsContext {
        agent_id: input.child_session_id.clone(),
        agent_type: agent_type
            .clone()
            .unwrap_or_else(|| DEFAULT_AGENT_NAME.to_string()),
        child_session_id: input.child_session_id.clone(),
        description: input
            .interaction_description
            .clone()
            .or_else(|| opts.and_then(|opts| opts.label.clone()))
            .or(agent_type)
            .unwrap_or_else(|| "workflow agent".to_string()),
        parent_tool_call_id: None,
        parent_turn_id: input.trace_context.turn_id.clone(),
    }
}

/// The child's event sink: it tells the parent's runtime of each event, on the thread that emits it.
struct ParentNotice {
    parent: Arc<AgentRuntime>,
    child_session_id: SessionId,
    trace_context: TraceContext,
    origin: ChildClientPortsContext,
}

impl SessionEventSink for ParentNotice {
    fn on_session_event(&self, event: &SessionEvent) {
        on_runtime::notify_external_child_session_event(
            &self.parent,
            &self.child_session_id,
            event,
            Some(self.trace_context.clone()),
            Some(&self.origin),
        );
    }
}

/// The options of a new context source.
fn context_options(deps: &ScriptWorkflowAgentRuntimeDeps) -> NodeContextSourceAdapterOptions {
    NodeContextSourceAdapterOptions {
        env: Some(deps.app_options.env.clone()),
    }
}

/// The options of a new execution adapter.
fn execution_options(deps: &ScriptWorkflowAgentRuntimeDeps) -> NodeExecutionAdapterOptions {
    let network = &deps.config_result.config.network;
    NodeExecutionAdapterOptions {
        network: Some(NetworkEgressEnvPolicy {
            http_proxy: network.http_proxy.clone(),
            no_proxy: network.no_proxy.clone(),
            ca_cert_file: network.ca_cert_file.clone(),
        }),
        output_root_dir: Some(join(&[&deps.storage_root, "cli", "exec"])),
        bash_output_temp_dir: Some(tmpdir(&deps.process_env)),
        process_env: Some(deps.app_options.env.clone()),
        ..NodeExecutionAdapterOptions::default()
    }
}

/// The options of a new web fetch client.
fn web_fetch_options(deps: &ScriptWorkflowAgentRuntimeDeps) -> NodeHttpClientAdapterOptions {
    let network = &deps.config_result.config.network;
    NodeHttpClientAdapterOptions {
        env: Some(deps.app_options.env.clone()),
        proxy_url: network.http_proxy.clone(),
        no_proxy: network.no_proxy.clone(),
        ca_cert_file: network.ca_cert_file.clone(),
        timeout_ms: Some(network.timeout),
        ..NodeHttpClientAdapterOptions::default()
    }
}

/// The options of a new skill adapter: the user's configured roots, the plugins' roots, the parent's
/// additional directories, and the SKILL.md paths that the user has disabled.
fn skill_options(deps: &ScriptWorkflowAgentRuntimeDeps) -> NodeSkillAdapterOptions {
    let config = &deps.config_result.config;
    NodeSkillAdapterOptions {
        roots: SkillRootResolutionOptions {
            home_directory: Some(deps.home_directory.clone()),
            additional_directories: deps.app_options.additional_directories.clone(),
            extra_roots: Some(config.skills.roots.clone()),
            extra_resolved_roots: Some(deps.plugin_skill_roots.clone()),
            ..SkillRootResolutionOptions::default()
        },
        disabled_paths: collect_disabled_paths(Some(&config.skill_overrides)),
    }
}

/// `createWorkflowChildSkillPort(deps)`: none where skills are off, else the port of the app's
/// options, else a new adapter.
pub fn create_workflow_child_skill_port(
    deps: &ScriptWorkflowAgentRuntimeDeps,
) -> Option<Arc<dyn SkillPort>> {
    let config = &deps.config_result.config;
    if !config.features.skill || !config.skills.enabled {
        return None;
    }
    Some(
        deps.app_options
            .skill_port
            .clone()
            .unwrap_or_else(|| Arc::new(create_node_skill_adapter(skill_options(deps)))),
    )
}

/// The three layers of the child's configuration, by themselves: no runtime is needed to ask them.
mod configuration {
    use zc_contracts::interfaces::execution_port::ExecutionShellSelection;
    use zc_contracts::interfaces::session_port::CollaborationMode;
    use zc_contracts::interfaces::session_store_port::SessionTaskType;
    use zc_contracts::workflow::script::WorkflowAgentCallInput;
    use zc_core::runtime::types::{AgentRuntimeConfig, AgentRuntimeSubagentsConfig, RuntimeError};
    use zc_shared::model_selection::ModelSelection;

    use super::DEFAULT_AGENT_NAME;
    use crate::app::provider_registry_selection::parse_provider_qualified_model_selection;

    /// What the parent's session gives to the layers.
    pub(super) struct Parent<'a> {
        pub(super) runtime_config: &'a AgentRuntimeConfig,
        pub(super) model_selection: Option<ModelSelection>,
        pub(super) shell_selection: Option<ExecutionShellSelection>,
        pub(super) session_id: &'a str,
        pub(super) working_directory: &'a str,
        /// Whether the app's options hand in the execution port; the parent's background lifecycle
        /// belongs to that port and to no other.
        pub(super) hands_in_execution_port: bool,
    }

    /// Lays the members that `$over` names over `$under`. Both structs are taken apart and built
    /// member by member, so a member that the list lacks does not compile.
    macro_rules! laid_over {
        ($under:expr, $over:expr, [$($member:ident),+ $(,)?]) => {{
            let under: AgentRuntimeConfig = $under;
            let AgentRuntimeConfig { $($member),+ } = $over;
            AgentRuntimeConfig { $($member: $member.or(under.$member)),+ }
        }};
    }

    /// The configuration of the child: the parent's without its prompt, the fixed members, the
    /// overrides last.
    pub(super) fn child_runtime_config(
        parent: &Parent<'_>,
        request: &WorkflowAgentCallInput,
        overrides: Option<&AgentRuntimeConfig>,
    ) -> Result<AgentRuntimeConfig, RuntimeError> {
        let opts = request.opts.as_ref();
        let inherited = parent.runtime_config;
        let is_actor = overrides.is_some_and(|overrides| overrides.workflow_actor.is_some());
        let system_prompt = if is_actor {
            None
        } else {
            opts.and_then(|opts| opts.system_prompt.clone())
                .or_else(|| inherited.system_prompt.clone())
        };
        // An empty model text counts as none.
        let requested = opts
            .and_then(|opts| opts.model.as_deref())
            .filter(|model| !model.is_empty());
        let model_selection = match requested {
            None => parent.model_selection.clone(),
            Some(model) => Some(parse_provider_qualified_model_selection(model).ok_or_else(
                || {
                    RuntimeError::new(format!(
                        "Workflow child model must be provider-qualified: {model}"
                    ))
                },
            )?),
        };
        let child = AgentRuntimeConfig {
            system_prompt,
            agent_name: Some(
                opts.and_then(|opts| opts.agent_type.clone())
                    .unwrap_or_else(|| DEFAULT_AGENT_NAME.to_string()),
            ),
            max_turns: opts
                .and_then(|opts| opts.max_turns)
                .map(|turns| u64::try_from(turns).unwrap_or(0))
                .or(inherited.max_turns),
            mode: Some(CollaborationMode::Yolo),
            model_selection,
            bash_shell_selection: parent.shell_selection.clone(),
            parent_session_id: Some(parent.session_id.to_string()),
            subagents: Some(AgentRuntimeSubagentsConfig {
                enabled: Some(false),
                ..AgentRuntimeSubagentsConfig::default()
            }),
            task_type: Some(SessionTaskType::WorkflowChild),
            dynamic_workflow_tools_on_demand: Some(false),
            tool_allowlist: opts.and_then(|opts| opts.tools.clone()),
            working_directory: Some(parent.working_directory.to_string()),
            bash_background_lifecycle: inherited
                .bash_background_lifecycle
                .clone()
                .filter(|_| parent.hands_in_execution_port),
            ..inherited.clone()
        };
        let Some(overrides) = overrides else {
            return Ok(child);
        };
        Ok(laid_over!(
            child,
            overrides.clone(),
            [
                tool_search,
                client_mode,
                delivery_kind,
                remote_session_id,
                bash_timeout_policy,
                presentation_surface,
                gen_ui_output_root,
                mode,
                plan_enabled,
                model_streaming,
                streaming_tool_execution,
                model_context_budget_strategy,
                max_turns,
                permission_timeout_ms,
                compact,
                target_completion_verification,
                mid_conversation_system,
                subagents,
                tool_allowlist,
                tool_disallowlist,
                toolset,
                tool_concurrency,
                runtime_features,
                model_anomaly_guard,
                mcp,
                plugin_reference_catalog,
                hooks,
                bash_shell_selection,
                embedded_search_backend,
                native_search_enhancements_enabled,
                embedded_search_branch_enabled,
                bash_background_lifecycle,
                memory,
                model_selection,
                title_generation,
                parent_session_id,
                task_type,
                dynamic_workflow_enabled,
                dynamic_workflow_tools_on_demand,
                system_prompt,
                workflow_actor,
                subagent_context,
                language,
                output_style,
                agent_name,
                working_directory,
                additional_directories,
                workspace_path,
                workspace_identity,
                env_info,
                current_date,
                user_instructions,
                project_context,
                skill_metadata_budget,
            ]
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::{Map, Value, json};
    use zc_core::runtime::types::{AgentRuntimeSubagentsConfig, WorkflowActorConfig};

    use super::*;

    const ROWS: &str =
        include_str!("../../../../lanes/t23/script_workflow_child_runtime_probe.out");

    fn rows() -> Vec<Value> {
        let rows: Vec<Value> = ROWS
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row"))
            .collect();
        assert_eq!(rows.len(), 45);
        rows
    }

    /// A member of a row; one that is not there is none.
    fn some<T: DeserializeOwned>(value: &Value) -> Option<T> {
        (!value.is_null()).then(|| serde_json::from_value(value.clone()).expect("a member"))
    }

    /// The first differences and their count; a difference names its case, never a value.
    fn none_differs(wrong: &[String]) {
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} differ: {first:?}", wrong.len());
    }

    fn config_of(told: &Value) -> AgentRuntimeConfig {
        AgentRuntimeConfig {
            mode: some(&told["mode"]),
            system_prompt: some(&told["systemPrompt"]),
            agent_name: some(&told["agentName"]),
            max_turns: some(&told["maxTurns"]),
            tool_allowlist: some(&told["toolAllowlist"]),
            tool_disallowlist: some(&told["toolDisallowlist"]),
            subagents: told.get("subagents").map(|it| AgentRuntimeSubagentsConfig {
                enabled: some(&it["enabled"]),
                auto_background_ms: some(&it["autoBackgroundMs"]),
                ..AgentRuntimeSubagentsConfig::default()
            }),
            task_type: some(&told["taskType"]),
            parent_session_id: some(&told["parentSessionId"]),
            dynamic_workflow_enabled: some(&told["dynamicWorkflowEnabled"]),
            dynamic_workflow_tools_on_demand: some(&told["dynamicWorkflowToolsOnDemand"]),
            model_selection: some(&told["modelSelection"]),
            bash_shell_selection: some(&told["bashShellSelection"]),
            working_directory: some(&told["workingDirectory"]),
            language: some(&told["language"]),
            additional_directories: some(&told["additionalDirectories"]),
            workspace_path: some(&told["workspacePath"]),
            workflow_actor: told.get("workflowActor").map(|it| WorkflowActorConfig {
                name: some(&it["name"]),
                persona: some(&it["persona"]),
            }),
            ..AgentRuntimeConfig::default()
        }
    }

    fn without_nulls(told: Value) -> Map<String, Value> {
        let Value::Object(mut told) = told else {
            panic!("an object");
        };
        told.retain(|_, value| !value.is_null());
        told
    }

    fn told_config(config: &AgentRuntimeConfig) -> Map<String, Value> {
        without_nulls(json!({
            "mode": config.mode,
            "systemPrompt": config.system_prompt,
            "agentName": config.agent_name,
            "maxTurns": config.max_turns,
            "toolAllowlist": config.tool_allowlist,
            "toolDisallowlist": config.tool_disallowlist,
            "subagents": config.subagents.as_ref().map(|it| without_nulls(json!({
                "enabled": it.enabled, "autoBackgroundMs": it.auto_background_ms,
            }))),
            "taskType": config.task_type,
            "parentSessionId": config.parent_session_id,
            "dynamicWorkflowEnabled": config.dynamic_workflow_enabled,
            "dynamicWorkflowToolsOnDemand": config.dynamic_workflow_tools_on_demand,
            "modelSelection": config.model_selection,
            "bashShellSelection": config.bash_shell_selection,
            "workingDirectory": config.working_directory,
            "language": config.language,
            "additionalDirectories": config.additional_directories,
            "workspacePath": config.workspace_path,
            "workflowActor": config.workflow_actor.as_ref().map(|it| without_nulls(json!({
                "name": it.name, "persona": it.persona,
            }))),
        }))
    }

    #[test]
    fn the_layers_of_the_configuration_are_as_every_row_says() {
        let mut wrong = Vec::new();
        for row in rows() {
            let (case, input) = (row["case"].as_str().expect("a name"), &row["input"]);
            let parent_config = config_of(&input["parentConfig"]);
            let overrides = input.get("overrides").map(config_of);
            let answer = configuration::child_runtime_config(
                &configuration::Parent {
                    runtime_config: &parent_config,
                    model_selection: some(&input["selection"]),
                    shell_selection: some(&input["shell"]),
                    session_id: "sess_parent",
                    working_directory: "/work/project",
                    hands_in_execution_port: false,
                },
                &some(&input["request"]).expect("a request"),
                overrides.as_ref(),
            );
            match answer {
                Err(error) => {
                    if row["throws"]["message"] != error.to_string() {
                        wrong.push(format!("{case}: the error"));
                    }
                }
                Ok(config) => {
                    let told = told_config(&config);
                    let Some(expected) = row["config"].as_object() else {
                        wrong.push(format!("{case}: no error"));
                        continue;
                    };
                    let names = expected.keys().chain(told.keys());
                    let mut names: Vec<_> = names
                        .filter(|name| expected.get(*name) != told.get(*name))
                        .collect();
                    names.sort();
                    names.dedup();
                    if !names.is_empty() {
                        wrong.push(format!("{case}: {names:?}"));
                    }
                }
            }
        }
        none_differs(&wrong);
    }

    /// The ports. The parent is a real runtime without a model; no agent runs, no program starts
    /// and no address is asked.
    mod ports {
        use std::collections::BTreeSet;
        use std::error::Error;
        use std::sync::{Mutex, PoisonError};

        use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
        use zc_adapters::image::index::create_jimp_image_processor_adapter;
        use zc_adapters::pdf::index::{
            PopplerPdfDocumentAdapterOptions, create_poppler_pdf_document_adapter,
        };
        use zc_adapters::storage::index::{
            NodeToolArtifactStoreOptions, create_node_tool_artifact_store,
        };
        use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
        use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
        use zc_contracts::events::session_events::SessionEventType;
        use zc_contracts::interfaces::browser_control_port::{
            BrowserBackendDescriptor, BrowserCommandResult, BrowserControlExecuteInput,
            BrowserControlListInput,
        };
        use zc_contracts::interfaces::execution_port::{
            ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
        };
        use zc_contracts::interfaces::mcp_port::{
            McpCallToolOptions, McpCallToolRequest, McpConnectOptions, McpConnectionSnapshot,
            McpServerConfig, McpServerStatus, McpToolCallResult, McpToolDescriptor,
        };
        use zc_contracts::interfaces::session_port::PortError;
        use zc_contracts::interfaces::shared::JsRecord;
        use zc_contracts::interfaces::workflow_escalate_port::{
            EscalateQuestionRequest, WorkflowEscalateOutcome,
        };
        use zc_contracts::interfaces::workflow_submit_port::{SubmitResultRequest, SubmitVerdict};
        use zc_contracts::logging::logger::LogContext;
        use zc_contracts::model::index::{ModelRequestAdmissionTicket, ModelRequestTarget};
        use zc_contracts::telemetry::agent_execution::{
            AgentStepSpanWriter, AgentStepTraceStart, AgentTelemetryCausation, AgentTurnSpanWriter,
            AgentTurnTraceStart, CompactionTraceStart, ContextCompactionSpanWriter,
            DetachedOperationSpanWriter, DetachedOperationTraceStart, ToolExecutionSpanWriter,
            ToolTraceStart,
        };
        use zc_core::permission::service::PermissionConfig;
        use zc_core::runtime::types::{
            HostBashBackgroundLifecycle, ProviderRuntimeHeadersPort,
            ProviderRuntimeHeadersRefreshInput, ProviderRuntimeHeadersRefreshResult,
        };
        use zc_core::tool::handlers::bash_background_lifecycle::{
            BashBackgroundLifecycleExecutionPort, BashBackgroundLifecycleMode,
            BashBackgroundLifecycleResult,
        };
        use zc_rt::CancelToken;

        use super::*;
        use crate::app::create_app::{CreateAgentRuntimeInput, assemble_agent_runtime_deps};
        use crate::app::runtime_config::tests::{options, scratch};

        /// A port that this test only recognizes, by the address of its `Arc`.
        struct Double;

        fn double() -> Arc<Double> {
            Arc::new(Double)
        }

        fn unasked<T>() -> Result<T, PortError> {
            Err(PortError::failed("nothing asks this port"))
        }

        impl Logger for Double {
            fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
                double()
            }
            fn debug(&self, _: &str, _: Option<&LogContext>) {}
            fn info(&self, _: &str, _: Option<&LogContext>) {}
            fn warn(&self, _: &str, _: Option<&LogContext>) {}
            fn error(&self, _: &str, _: Option<&(dyn Error + 'static)>, _: Option<&LogContext>) {}
        }

        impl ExecutionPort for Double {
            fn run(
                &self,
                _: &ExecutionRequest,
                _: &ExecutionRunOptions,
                _: &CancelToken,
            ) -> Result<ExecutionResult, PortError> {
                unasked()
            }
        }

        impl BashBackgroundLifecycleExecutionPort for Double {
            fn run_bash_with_background_lifecycle(
                &self,
                _: &ExecutionRequest,
                _: BashBackgroundLifecycleMode,
                _: &ExecutionRunOptions,
                _: &CancelToken,
            ) -> Result<BashBackgroundLifecycleResult, PortError> {
                unasked()
            }
        }

        impl McpPort for Double {
            fn connect_configured_servers(
                &self,
                _: &[(String, McpServerConfig)],
                _: &McpConnectOptions,
                _: &CancelToken,
            ) -> Result<McpConnectionSnapshot, PortError> {
                unasked()
            }
            fn connect_server(
                &self,
                _: &str,
                _: &McpServerConfig,
                _: &McpConnectOptions,
                _: &CancelToken,
            ) -> Result<McpServerStatus, PortError> {
                unasked()
            }
            fn disconnect_server(&self, _: &str) -> Result<Option<McpServerStatus>, PortError> {
                unasked()
            }
            fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
                unasked()
            }
            fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
                unasked()
            }
            fn call_tool(
                &self,
                _: &McpCallToolRequest,
                _: &McpCallToolOptions,
                _: &CancelToken,
            ) -> Result<McpToolCallResult, PortError> {
                unasked()
            }
            fn close(&self) -> Result<(), PortError> {
                Ok(())
            }
        }

        impl WorkflowSubmitPort for Double {
            fn respond(&self, _: SubmitResultRequest) -> Result<SubmitVerdict, PortError> {
                unasked()
            }
        }

        impl WorkflowEscalatePort for Double {
            fn escalate(
                &self,
                _: EscalateQuestionRequest,
            ) -> Result<WorkflowEscalateOutcome, PortError> {
                unasked()
            }
        }

        impl ModelRequestAdmission for Double {
            fn acquire(
                &self,
                _: &ModelRequestTarget,
                _: &CancelToken,
            ) -> Result<Box<dyn ModelRequestAdmissionTicket>, PortError> {
                unasked()
            }
        }

        impl ProviderRuntimeHeadersPort for Double {
            fn refresh_before_model_request(
                &self,
                _: ProviderRuntimeHeadersRefreshInput,
            ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError> {
                Err(RuntimeError::new("nothing asks this port"))
            }
        }

        impl AgentExecutionTelemetryPort for Double {
            fn capture_causation(&self) -> Option<AgentTelemetryCausation> {
                some(&json!({
                    "isRemote": false, "spanId": "span_c", "traceFlags": 1, "traceId": "trace_c",
                }))
            }
            fn start_compaction(
                &self,
                _: &CompactionTraceStart,
            ) -> Box<dyn ContextCompactionSpanWriter> {
                unreachable!("no agent runs")
            }
            fn start_detached_operation(
                &self,
                _: &DetachedOperationTraceStart,
            ) -> Box<dyn DetachedOperationSpanWriter> {
                unreachable!("no agent runs")
            }
            fn start_step(&self, _: &AgentStepTraceStart) -> Box<dyn AgentStepSpanWriter> {
                unreachable!("no agent runs")
            }
            fn start_tool(&self, _: &ToolTraceStart) -> Box<dyn ToolExecutionSpanWriter> {
                unreachable!("no agent runs")
            }
            fn start_turn(&self, _: &AgentTurnTraceStart) -> Box<dyn AgentTurnSpanWriter> {
                unreachable!("no agent runs")
            }
            fn abandon_session(&self, _: &str) {}
        }

        /// The parent's browser port: it derives a child's port or none, and keeps what it was
        /// asked.
        struct Browser {
            derived: Option<Arc<dyn BrowserControlPort>>,
            asked: Mutex<Vec<Value>>,
        }

        impl BrowserControlPort for Browser {
            fn list(
                &self,
                _: &BrowserControlListInput,
                _: &CancelToken,
            ) -> Result<Vec<BrowserBackendDescriptor>, PortError> {
                unasked()
            }
            fn execute(
                &self,
                _: &BrowserControlExecuteInput,
                _: &CancelToken,
            ) -> Result<BrowserCommandResult, PortError> {
                unasked()
            }
            fn for_child_session(
                &self,
                input: &BrowserChildSessionInput,
            ) -> Option<Arc<dyn BrowserControlPort>> {
                let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
                asked.push(json!(input));
                self.derived.clone()
            }
        }

        fn browser(derived: Option<Arc<dyn BrowserControlPort>>) -> Arc<Browser> {
            Arc::new(Browser {
                derived,
                asked: Mutex::default(),
            })
        }

        /// The ports of a row by their addresses, with the names that the record gives them.
        struct Known {
            handed: BTreeSet<String>,
            ports: Vec<(usize, String)>,
        }

        fn address<T: ?Sized>(port: &Arc<T>) -> usize {
            Arc::as_ptr(port).cast::<()>() as usize
        }

        impl Known {
            fn of(row: &Value) -> Known {
                let mut handed = BTreeSet::new();
                for kind in ["deps", "options", "input"] {
                    let names = row["input"]["given"][kind].as_array().expect("a list");
                    handed.extend(
                        names
                            .iter()
                            .map(|name| format!("given {kind} {}", name.as_str().expect("a name"))),
                    );
                }
                Known {
                    handed,
                    ports: Vec::new(),
                }
            }

            fn always<T: ?Sized>(&mut self, name: &str, port: Arc<T>) -> Arc<T> {
                self.ports.push((address(&port), name.to_string()));
                port
            }

            fn if_handed<T: ?Sized>(&mut self, name: &str, port: Arc<T>) -> Option<Arc<T>> {
                self.handed.contains(name).then(|| self.always(name, port))
            }

            /// The name of a port; `else_named` for one that no one handed in.
            fn name<T: ?Sized>(&self, port: &Option<Arc<T>>, else_named: &str) -> Value {
                let Some(port) = port else {
                    return Value::Null;
                };
                let known = self.ports.iter().find(|(at, _)| *at == address(port));
                json!(known.map_or(else_named, |(_, name)| name.as_str()))
            }
        }

        fn typed<T: DeserializeOwned>(value: &Value) -> T {
            some(value).expect("a value")
        }

        fn session_store() -> Arc<dyn SessionStorePort> {
            let options = SqliteSessionStoreOptions {
                db_path: Some(":memory:".to_string()),
                ..Default::default()
            };
            Arc::new(SqliteSessionStore::open(&options, None).expect("the store opens"))
        }

        fn config_result(place: &str) -> ConfigResult {
            create_config(&ConfigFactoryOptions {
                skip_user_config: true,
                working_directory: Some(place.to_string()),
                home: place.to_string(),
                ..ConfigFactoryOptions::default()
            })
        }

        /// The parent's runtime, session `sess_parent`: no model, no program.
        fn parent(place: &str) -> Arc<AgentRuntime> {
            let input = CreateAgentRuntimeInput {
                session_id: "sess_parent".to_string(),
                runtime_config: AgentRuntimeConfig {
                    working_directory: Some(place.to_string()),
                    ..AgentRuntimeConfig::default()
                },
                options: ZCodeAppOptions {
                    provider_runtime_headers_port: Some(double()),
                    ..options(false)
                },
                config_result: Arc::new(config_result(place)),
                session_store: Some(session_store()),
                session_mailbox_port: None,
                logger: None,
                execution_port: Some(double()),
                workspace_hook_admission: None,
                workspace_hook_snapshot: None,
                file_system_port: None,
                http_client_port: None,
                image_processor_port: None,
                pdf_document_port: None,
                artifact_store: None,
                mcp_port: None,
                model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
                model_io_dir: None,
                permission_service: None,
                app_version: None,
                trace_context: TraceContext::new("trace_parent"),
                home_directory: Some(place.to_string()),
                extra_resolved_skill_roots: Vec::new(),
                disabled_skill_paths: Vec::new(),
                workflow_port: None,
            };
            let deps = assemble_agent_runtime_deps(&input);
            AgentRuntime::new(input.session_id, input.runtime_config, deps)
                .expect("the parent constructs")
        }

        /// The environment that stands for the process's where a row hands none in.
        fn process_environment() -> EnvRecord {
            typed(&json!({ "THE": "PROCESS'S", "TMPDIR": "/work/tmp" }))
        }

        /// The dependencies of a row.
        fn deps_of(
            row: &Value,
            known: &mut Known,
            runtime: &Arc<AgentRuntime>,
            place: &str,
        ) -> ScriptWorkflowAgentRuntimeDeps {
            let input = &row["input"];
            let mut result = config_result(place);
            let config = &mut result.config;
            let network = &input["network"];
            config.network.http_proxy = some(&network["httpProxy"]);
            config.network.no_proxy = some(&network["noProxy"]);
            config.network.ca_cert_file = some(&network["caCertFile"]);
            config.network.timeout = typed(&network["timeout"]);
            config.features.skill = typed(&input["features"]["skill"]);
            config.skills.enabled = typed(&input["skills"]["enabled"]);
            config.skills.roots = typed(&input["skills"]["roots"]);
            config.skill_overrides = some(&input["skillOverrides"]).unwrap_or_default();

            let context = || -> Arc<dyn ContextSourcePort> {
                Arc::new(create_node_context_source_adapter(
                    NodeContextSourceAdapterOptions {
                        env: Some(EnvRecord::new()),
                    },
                ))
            };
            let files = || -> Arc<dyn FileSystemPort> {
                Arc::new(create_node_file_system_adapter(
                    NodeFileSystemAdapterOptions::default(),
                ))
            };
            let http = || {
                create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
                    env: Some(EnvRecord::new()),
                    ..NodeHttpClientAdapterOptions::default()
                })
            };
            let skills: Arc<dyn SkillPort> =
                Arc::new(create_node_skill_adapter(NodeSkillAdapterOptions::default()));
            let broker =
                on_runtime::create_child_client_ports(runtime, ChildClientPortsContext::default())
                    .permission_broker
                    .expect("the parent has a broker");
            let resolve: zc_core::runtime::types::ResolveEffectiveModelSelection =
                Arc::new(|_| unreachable!("no agent runs"));
            let app_options = ZCodeAppOptions {
                additional_directories: some(&input["additionalDirectories"]),
                env: some(&input["env"]).unwrap_or_else(process_environment),
                context_source_port: known.if_handed("given options contextSourcePort", context()),
                execution_port: known
                    .if_handed::<dyn ExecutionPort>("given options executionPort", double()),
                file_system_port: known.if_handed("given options fileSystemPort", files()),
                http_client_port: known.if_handed("given options httpClientPort", http()),
                skill_port: known.if_handed("given options skillPort", skills),
                resolve_effective_model_selection: known
                    .if_handed("given options resolveEffectiveModelSelection", resolve),
                provider_runtime_headers_port: known.if_handed::<dyn ProviderRuntimeHeadersPort>(
                    "given options providerRuntimeHeadersPort",
                    double(),
                ),
                permission_broker: known.if_handed("given options permissionBroker", broker),
                ..options(false)
            };
            let artifacts: Arc<dyn ToolArtifactStorePort> = Arc::new(
                create_node_tool_artifact_store(&NodeToolArtifactStoreOptions {
                    image_cache_root_dir: format!("{place}/image-cache"),
                    pdf_cache_root_dir: None,
                    root_dir: format!("{place}/artifacts"),
                    video_cache_root_dir: format!("{place}/video-cache"),
                }),
            );
            let pdf: Arc<dyn PdfDocumentPort> = Arc::new(create_poppler_pdf_document_adapter(
                PopplerPdfDocumentAdapterOptions {
                    execution_port: double(),
                    temp_root: None,
                },
            ));
            let images: Arc<dyn ImageProcessorPort> =
                Arc::new(create_jimp_image_processor_adapter());
            let factory: RuntimeModelFactory = Arc::new(|_| Err(RuntimeError::new("no model")));
            let permissions = Arc::new(PermissionService::new(PermissionConfig {
                allowed_tools: Default::default(),
                auto_approve_high_risk: false,
                disallowed_tools: Default::default(),
                allow_medium_risk_in_auto_mode: false,
            }));
            known.always(
                "parent eventStore",
                on_runtime::get_session_event_store(runtime),
            );
            ScriptWorkflowAgentRuntimeDeps {
                agent_telemetry: known.if_handed::<dyn AgentExecutionTelemetryPort>(
                    "given deps agentTelemetry",
                    double(),
                ),
                app_options,
                app_version: "1.2.3".to_string(),
                artifact_store: known.if_handed("given deps artifactStore", artifacts),
                config_result: Arc::new(result),
                context_source_port: known.if_handed("given deps contextSourcePort", context()),
                file_system_port: known.always("given deps fileSystemPort", files()),
                http_client_port: known.if_handed("given deps httpClientPort", http()),
                image_processor_port: known.always("given deps imageProcessorPort", images),
                pdf_document_port: known.if_handed("given deps pdfDocumentPort", pdf),
                logger: known.always::<dyn Logger>("given deps logger", double()),
                mcp_port: known.if_handed::<dyn McpPort>("given deps mcpPort", double()),
                model_factory: known.always("given deps modelFactory", factory),
                permission_service: known.always("given deps permissionService", permissions),
                plugin_skill_roots: typed(&input["pluginSkillRoots"]),
                runtime: runtime.clone(),
                runtime_config: {
                    let told = config_of(&input["parentConfig"]);
                    Arc::new(move || told.clone())
                },
                session_id: "sess_parent".to_string(),
                session_store: known.always("given deps sessionStore", session_store()),
                storage_root: "/work/storage".to_string(),
                working_directory: "/work/project".to_string(),
                process_env: process_environment(),
                home_directory: "/work/home".to_string(),
            }
        }

        fn input_of<'a>(
            row: &Value,
            known: &mut Known,
            deps: &'a ScriptWorkflowAgentRuntimeDeps,
            request: &'a WorkflowAgentCallInput,
            browser: Option<Arc<Browser>>,
        ) -> CreateScriptWorkflowAgentRuntimeInput<'a> {
            let input = &row["input"];
            CreateScriptWorkflowAgentRuntimeInput {
                child_session_id: "sess_child".to_string(),
                deps,
                request,
                trace_context: typed(&input["trace"]),
                config_overrides: None,
                workflow_submit_port: known.if_handed::<dyn WorkflowSubmitPort>(
                    "given input workflowSubmitPort",
                    double(),
                ),
                workflow_submit_schema: some(&input["submitSchema"]),
                workflow_escalate_port: known.if_handed::<dyn WorkflowEscalatePort>(
                    "given input workflowEscalatePort",
                    double(),
                ),
                model_request_admission: known.if_handed::<dyn ModelRequestAdmission>(
                    "given input modelRequestAdmission",
                    double(),
                ),
                interaction_description: some(&input["interactionDescription"]),
                browser_control_port: browser.map(|port| {
                    known.always::<dyn BrowserControlPort>("given input browserControlPort", port)
                }),
            }
        }

        /// The ports as the record names them.
        fn told_ports(ports: &AgentRuntimeDeps, known: &Known) -> Map<String, Value> {
            let causation = ports.agent_telemetry_causation.as_ref();
            let linked = matches!(
                ports.agent_telemetry_causation_mode,
                Some(AgentTelemetryCausationMode::LinkedRoot)
            );
            without_nulls(json!({
                "agentTelemetry": known.name(&ports.agent_telemetry, "made"),
                "agentTelemetryCausation": causation.map(|_| "the causation"),
                "agentTelemetryCausationMode": linked.then_some("linked_root"),
                "appVersion": ports.app_version,
                "artifactStore": known.name(&ports.artifact_store, "made"),
                "browserControlPort": known.name(&ports.browser_control_port, "made"),
                "contextSourcePort": known.name(&ports.context_source_port, "made context"),
                "eventStore": known.name(&Some(ports.event_store.clone()), "made"),
                "executionPort": known.name(&ports.execution_port, "made exec"),
                "fileSystemPort": known.name(&ports.file_system_port, "made fs"),
                "httpClientPort": known.name(&ports.http_client_port, "made http"),
                "imageProcessorPort": known.name(&ports.image_processor_port, "made"),
                "pdfDocumentPort": known.name(&ports.pdf_document_port, "made"),
                "logger": known.name(&ports.logger, "made"),
                "mcpPort": known.name(&ports.mcp_port, "made"),
                "modelFactory": known.name(&Some(ports.model_factory.clone()), "made"),
                "resolveEffectiveModelSelection":
                    known.name(&ports.resolve_effective_model_selection, "made"),
                "permissionBroker":
                    known.name(&ports.permission_broker, "child permissionBroker"),
                "providerRuntimeHeadersPort": known.name(
                    &ports.provider_runtime_headers_port, "child providerRuntimeHeadersPort",
                ),
                "permissionService": known.name(&ports.permission_service, "made"),
                "sessionStore": known.name(&ports.session_store, "made"),
                "skillPort": known.name(&ports.skill_port, "made skills"),
                "traceContext": ports.trace_context,
                "workflowSubmitPort": known.name(&ports.workflow_submit_port, "made"),
                "workflowSubmitSchema": ports.workflow_submit_schema,
                "workflowEscalatePort": known.name(&ports.workflow_escalate_port, "made"),
                "modelRequestAdmission": known.name(&ports.model_request_admission, "made"),
            }))
        }

        /// The options of the adapters that were made, as the record holds them. The port always has
        /// an environment: where the row handed none in, the fixture's stands for the process's, and
        /// the context source, which the original then gives none, has it too.
        fn told_made(told: &Map<String, Value>, deps: &ScriptWorkflowAgentRuntimeDeps) -> Value {
            let is_made = |name: &str, made: &str| told.get(name) == Some(&json!(made));
            let environment = |env: Option<EnvRecord>| match env {
                Some(env) if env == process_environment() => json!("THE PROCESS'S"),
                env => json!(env),
            };
            let mut made = Vec::new();
            if is_made("contextSourcePort", "made context") {
                let env = Some(environment(context_options(deps).env))
                    .filter(|env| *env != json!("THE PROCESS'S"));
                made.push(json!(["context", without_nulls(json!({ "env": env }))]));
            }
            if is_made("executionPort", "made exec") {
                let options = execution_options(deps);
                let network = options.network.expect("the network settings");
                made.push(json!(["exec", {
                    "network": without_nulls(json!({
                        "httpProxy": network.http_proxy, "noProxy": network.no_proxy,
                        "caCertFile": network.ca_cert_file,
                    })),
                    "outputRootDir": options.output_root_dir,
                    "bashOutputTempDir": options.bash_output_temp_dir,
                    "processEnv": environment(options.process_env),
                }]));
            }
            if is_made("fileSystemPort", "made fs") {
                made.push(json!(["fs"]));
            }
            if is_made("httpClientPort", "made http") {
                let options = web_fetch_options(deps);
                made.push(json!([
                    "http",
                    without_nulls(json!({
                        "env": environment(options.env), "proxyUrl": options.proxy_url,
                        "noProxy": options.no_proxy, "caCertFile": options.ca_cert_file,
                        "timeoutMs": options.timeout_ms,
                    }))
                ]));
            }
            if is_made("skillPort", "made skills") {
                let options = skill_options(deps);
                assert_eq!(options.roots.home_directory.as_deref(), Some("/work/home"));
                made.push(json!([
                    "skills",
                    without_nulls(json!({
                        "additionalDirectories": options.roots.additional_directories,
                        "extraRoots": options.roots.extra_roots,
                        "extraResolvedRoots": options.roots.extra_resolved_roots,
                        "disabledPaths": options.disabled_paths,
                    }))
                ]));
            }
            json!(made)
        }

        fn told_origin(origin: &ChildClientPortsContext) -> Value {
            assert!(origin.parent_tool_call_id.is_none(), "no call of a tool");
            json!(without_nulls(json!({
                "agentId": origin.agent_id, "agentType": origin.agent_type,
                "childSessionId": origin.child_session_id, "description": origin.description,
                "parentTurnId": origin.parent_turn_id,
            })))
        }

        /// The argument of the row's call of a method of the parent.
        fn asked_of_the_parent(row: &Value, method: &str) -> Vec<Value> {
            let calls = row["parent"].as_array().expect("the calls");
            let calls = calls.iter().filter(|call| call[0] == method);
            calls.map(|call| call[1].clone()).collect()
        }

        #[test]
        fn the_ports_are_as_every_row_says() {
            let place = scratch("workflow-child-ports");
            let runtime = parent(&place);
            let (mut wrong, mut compared) = (Vec::new(), 0);
            for row in rows() {
                if row.get("throws").is_some() {
                    continue;
                }
                compared += 1;
                let case = row["case"].as_str().expect("a name");
                let mut known = Known::of(&row);
                let deps = deps_of(&row, &mut known, &runtime, &place);
                let browser = row["input"].get("browser").map(|kind| {
                    let derived = (kind == "answers").then(|| {
                        known.always::<dyn BrowserControlPort>(
                            "child browserControlPort",
                            browser(None),
                        )
                    });
                    browser(derived)
                });
                let request = typed(&row["input"]["request"]);
                let input = input_of(&row, &mut known, &deps, &request, browser.clone());
                let origin = told_origin(&interaction_origin(&input));
                let ports = child_runtime_deps(input);
                let told = told_ports(&ports, &known);
                if row["deps"].as_object() != Some(&told) {
                    wrong.push(format!("{case}: the ports"));
                }
                if row["made"] != told_made(&told, &deps) {
                    wrong.push(format!("{case}: the options of the new adapters"));
                }
                if asked_of_the_parent(&row, "createChildClientPorts") != [origin] {
                    wrong.push(format!("{case}: who asks"));
                }
                if let Some(browser) = browser
                    && row["input"]["browser"] != "has no such function"
                {
                    let asked = browser.asked.lock().unwrap_or_else(PoisonError::into_inner);
                    if asked_of_the_parent(&row, "forChildSession") != *asked {
                        wrong.push(format!("{case}: what the browser port is asked"));
                    }
                }
            }
            none_differs(&wrong);
            assert_eq!(compared, 42);
        }

        /// A member of the port alone, so no row holds it: the parent's background lifecycle belongs
        /// to its execution port.
        #[test]
        fn the_background_lifecycle_is_inherited_with_the_execution_port_alone() {
            let request = typed(&json!({ "prompt": "do it" }));
            let parent_config = AgentRuntimeConfig {
                bash_background_lifecycle: Some(HostBashBackgroundLifecycle(double())),
                ..AgentRuntimeConfig::default()
            };
            let inherits = |hands_in_execution_port| {
                let parent = configuration::Parent {
                    runtime_config: &parent_config,
                    model_selection: None,
                    shell_selection: None,
                    session_id: "sess_parent",
                    working_directory: "/work/project",
                    hands_in_execution_port,
                };
                configuration::child_runtime_config(&parent, &request, None)
                    .expect("a configuration")
                    .bash_background_lifecycle
                    .is_some()
            };
            assert!(inherits(true), "with the port of the app's options");
            assert!(!inherits(false), "with an adapter of this file");
        }

        #[derive(Default)]
        struct Recorder(Mutex<Vec<SessionEvent>>);

        impl SessionEventSink for Recorder {
            fn on_session_event(&self, event: &SessionEvent) {
                let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                seen.push(event.clone());
            }
        }

        /// The child's sink tells the parent's sinks; a permission event comes a second time as one
        /// of the parent's session, with the text that names the asking agent.
        #[test]
        fn an_event_of_the_child_reaches_the_sinks_of_the_parent() {
            let place = scratch("workflow-child-sink");
            let runtime = parent(&place);
            let recorder = Arc::new(Recorder::default());
            let _subscribed = on_runtime::subscribe_events(&runtime, recorder.clone());
            let rows = rows();
            let row = rows
                .iter()
                .find(|row| row["case"] == "a description of its own")
                .expect("the row");
            let mut known = Known::of(row);
            let deps = deps_of(row, &mut known, &runtime, &place);
            let request = typed(&row["input"]["request"]);
            let input = input_of(row, &mut known, &deps, &request, None);
            let sink = child_runtime_deps(input).event_sink.expect("a sink");
            sink.on_session_event(&SessionEvent {
                id: "event_1".to_string(),
                session_id: "sess_child".to_string(),
                turn_id: None,
                type_: SessionEventType::PermissionRequested,
                timestamp: 0,
                trace_id: "trace_1".to_string(),
                sequence_number: 1,
                payload: json!({ "toolCallId": "call_1", "toolName": "Bash", "requestId": "r" }),
            });
            let seen = recorder.0.lock().unwrap_or_else(PoisonError::into_inner);
            let sessions: Vec<_> = seen.iter().map(|event| event.session_id.as_str()).collect();
            assert_eq!(sessions, ["sess_child", "sess_parent"]);
            let mirrored = seen[1].payload.to_string();
            assert!(mirrored.contains("critic (s1@1)"), "who asks");
        }

        /// The whole function: the three errors of the rows by their text, and a runtime that is
        /// built with the child's session and the parent's event store. No agent runs.
        #[test]
        fn a_runtime_is_built_or_the_model_is_refused() {
            let place = scratch("workflow-child-whole");
            let runtime = parent(&place);
            let mut refused = 0;
            for row in rows() {
                let is_plain = row["case"] == "plain";
                if row.get("throws").is_none() && !is_plain {
                    continue;
                }
                let mut known = Known::of(&row);
                let deps = deps_of(&row, &mut known, &runtime, &place);
                let request = typed(&row["input"]["request"]);
                let input = input_of(&row, &mut known, &deps, &request, None);
                match create_script_workflow_agent_runtime(input) {
                    Err(error) => {
                        assert_eq!(row["throws"]["message"], error.to_string());
                        refused += 1;
                    }
                    Ok(child) => {
                        assert!(is_plain, "a model without its provider was taken");
                        assert_eq!(on_runtime::get_session_id(&child), "sess_child");
                        let stores = [&child, &runtime]
                            .map(|it| address(&on_runtime::get_session_event_store(it)));
                        assert_eq!(stores[0], stores[1], "one event store");
                    }
                }
            }
            assert_eq!(refused, 3);
        }
    }
}
