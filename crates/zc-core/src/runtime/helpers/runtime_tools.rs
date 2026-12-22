//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/runtime-tools.ts` (291 lines): the
//! runtime constructor's tooling: built-in tool registration, the hook runner and the tool
//! executor.
//!
//! `initialize_runtime_tooling(runtime: &Arc<AgentRuntime>, deps: &AgentRuntimeDeps,
//! session_id: &SessionId) -> RuntimeTooling` compiles (a direct callee of
//! `AgentRuntime::new`). Runtime methods are called as the callee file's free function (ruling
//! R-T5-15). Statement gates (ruling R-T10-12), each marked `WAITS ON` in place:
//! - `enqueue_background_task_notification` of the executor's options WAITS ON
//!   `crate::runtime::methods::background_notifications::enqueue_background_task_notification`
//!   (gated in lane t5's file on `residency::track_residency_blocking_work`).
//!
//! Deviations from one to one, each with its reason in place:
//! - `includeSendMessage` is `subagent_port.is_some()`: the original tests whether the port has
//!   the optional `sendMessage`; the Rust `SubagentPort` gives every port a default method, so
//!   the difference is not observable (request R-T6-30 in `lanes/t6/STATUS.md`).
//! - The mailbox hooks are registered only on a runner this file creates in memory: the
//!   original also registers them on the configured runner (`"register" in hookRunner`), but
//!   `create_configured_hook_runner` returns `Arc<dyn HookRunner>` and the trait has no
//!   `register` (request R-T6-31).
//! - `agentTelemetry` / `agentTelemetryActorKind` are `None` (PORTING.md section 7: telemetry is
//!   not ported; `AgentRuntimeInternal` holds no facade).
//! - `normalizeSubagentBackgroundBashMaxMs` takes `Option<f64>` (a JS number or `undefined`) and
//!   returns the truncated value as `f64`, as the original's `number`.

use std::sync::Arc;

use crate::hooks::types::HookRunner;
use crate::tool::executor::types::ToolExecutor;

pub use on_tooling::initialize_runtime_tooling;

/// `DEFAULT_SUBAGENT_BACKGROUND_BASH_MAX_MS`.
pub const DEFAULT_SUBAGENT_BACKGROUND_BASH_MAX_MS: f64 = 3_600_000.0;

/// The value of `initializeRuntimeTooling`: `{ executor, hookRunner? }`.
#[derive(Clone)]
pub struct RuntimeTooling {
    /// `executor`.
    pub executor: Arc<dyn ToolExecutor>,
    /// `hookRunner`.
    pub hook_runner: Option<Arc<dyn HookRunner>>,
}

mod on_tooling {
    use std::sync::Arc;

    use serde_json::json;
    use zc_contracts::errors::index::{CoreErrorType, create_core_error};
    use zc_contracts::hooks::index::HooksRuntimeConfig;
    use zc_contracts::interfaces::session_port::{
        CollaborationMode, TurnSteerDeliveryMode, TurnSteerInput, TurnSteerResult,
    };
    use zc_contracts::interfaces::session_store_port::SessionTaskType;
    use zc_contracts::interfaces::shared::SessionId;
    use zc_contracts::tracing::tracer::TraceContext;

    use super::{RuntimeTooling, normalize_subagent_background_bash_max_ms};
    use crate::agent::loaded_skills::session_has_loaded_skill;
    use crate::hooks::configured_runner::create_configured_hook_runner;
    use crate::hooks::runner::InMemoryHookRunner;
    use crate::hooks::session_mailbox::{
        SessionMailboxHookRegistrationsOptions, create_session_mailbox_hook_registrations,
    };
    use crate::hooks::types::{ConfiguredHookRunnerOptions, HookRunner, HookRunnerOptions};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::{get_current_trace_context, trace_log_context};
    use crate::runtime::helpers::project_memory::resolve_enabled_project_memory_root;
    use crate::runtime::helpers::tool_allowlist::{
        resolve_built_in_tool_allowlist, resolve_runtime_disallowed_tools,
        resolve_runtime_dynamic_workflow_tools_included,
    };
    use crate::runtime::internal_methods::SteerInputArg;
    use crate::runtime::methods::background::stop_background_task;
    use crate::runtime::methods::background_stop_types::{
        RuntimeBackgroundStopOptions, RuntimeBackgroundStopResult, RuntimeBackgroundStopStatus,
    };
    use crate::runtime::methods::config::on_runtime::set_working_directory;
    use crate::runtime::methods::embedded_search_branch::resolve_runtime_embedded_search_enabled;
    use crate::runtime::methods::events::append_event;
    use crate::runtime::methods::runtime_command_generation::is_stale_branch_runtime_task_event;
    use crate::runtime::methods::session_shell_environment::get_session_shell_selection_from_config;
    use crate::runtime::methods::steering::steer_turn;
    use crate::runtime::session_mode_port::create_runtime_session_mode_port;
    use crate::runtime::types::{AgentRuntimeDeps, RuntimeError, ThrownError};
    use crate::runtime_task::notification_policy::{
        SealedSubagentBashNotificationInput, should_suppress_sealed_subagent_bash_notification,
    };
    use crate::tool::executor::create_tool_executor;
    use crate::tool::executor::types::{
        BackgroundTaskNotificationPolicyInput, EnqueueBackgroundTaskNotification, ToolExecutor,
        ToolExecutorOptions,
    };
    use crate::tool::handlers::index::{RegisterBuiltInToolsOptions, register_built_in_tools};
    use crate::tool::types::{
        BackgroundTaskControlPort, BackgroundTaskControlStopFailure,
        BackgroundTaskControlStopOptions, BackgroundTaskControlStopResult, ToolError,
        ToolRuntimeScope,
    };

    /// `EMPTY_RUNTIME_HOOK_CONFIG`.
    fn empty_runtime_hook_config() -> HooksRuntimeConfig {
        HooksRuntimeConfig {
            enabled: false,
            events: Default::default(),
            max_output_bytes: 32_768,
            timeout_ms: 60_000,
        }
    }

    /// The trace of an event a port emits: `getCurrentTraceContext() ?? runtime.rootTraceContext`.
    fn current_or_root_trace(runtime: &AgentRuntime) -> TraceContext {
        get_current_trace_context().unwrap_or_else(|| runtime.lock().root_trace_context.clone())
    }

    /// `initializeRuntimeTooling(runtime, deps, sessionId)`.
    pub fn initialize_runtime_tooling(
        runtime: &Arc<AgentRuntime>,
        deps: &AgentRuntimeDeps,
        session_id: &SessionId,
    ) -> RuntimeTooling {
        register_runtime_built_in_tools(runtime, deps);
        let hook_runner = create_runtime_hook_runner(runtime, deps, session_id);
        let executor = match deps.tool_executor.clone() {
            Some(executor) => executor,
            None => create_runtime_tool_executor(runtime, deps, hook_runner.clone()),
        };
        RuntimeTooling {
            executor,
            hook_runner,
        }
    }

    /// `registerRuntimeBuiltInTools(runtime, deps)`.
    fn register_runtime_built_in_tools(runtime: &Arc<AgentRuntime>, deps: &AgentRuntimeDeps) {
        let browser_use_enabled = resolve_runtime_browser_use_enabled(runtime, deps);
        let embedded_search_enabled = resolve_runtime_embedded_search_enabled(runtime);
        let (registry, options) = {
            let state = runtime.lock();
            let node_repl_enabled = state
                .config
                .runtime_features
                .as_ref()
                .and_then(|features| features.node_repl)
                == Some(true);
            let is_subagent_child = state.config.task_type == Some(SessionTaskType::SubagentChild);
            let options = RegisterBuiltInToolsOptions {
                bash_timeout_policy: state.config.bash_timeout_policy,
                include_skill: Some(state.skill_port.is_some()),
                include_agent: Some(state.subagent_port.is_some()),
                // Deviation (module doc): every Rust SubagentPort has `send_message`.
                include_send_message: Some(state.subagent_port.is_some()),
                include_respond_to_coordinator: Some(
                    is_subagent_child && deps.coordinator_response_port.is_some(),
                ),
                // submit_result is registered only for a workflow actor with a submit port.
                include_submit_result: Some(deps.workflow_submit_port.is_some()),
                submit_result_schema: deps.workflow_submit_schema.clone(),
                include_escalate: Some(deps.workflow_escalate_port.is_some()),
                include_workflow: Some(deps.workflow_port.is_some()),
                include_automation: Some(deps.automation_port.is_some() && !is_subagent_child),
                include_off_peak: Some(deps.off_peak_port.is_some() && !is_subagent_child),
                include_dynamic_workflow: Some(resolve_runtime_dynamic_workflow_tools_included(
                    &state.config,
                    state.dynamic_workflow_tools_activated,
                )),
                // node_repl and browser-use follow runtimeFeatures, not the host capability.
                include_node_repl: Some(node_repl_enabled),
                include_browser_use: Some(browser_use_enabled),
                embedded_search_enabled: Some(embedded_search_enabled),
                allowed_tools: resolve_built_in_tool_allowlist(&state.config),
                disallowed_tools: resolve_runtime_disallowed_tools(&state.config),
                silent_duplicate_warnings: None,
            };
            (state.registry.clone(), options)
        };
        register_built_in_tools(registry.as_ref(), options);
    }

    /// `createRuntimeHookRunner(runtime, deps, sessionId)`.
    fn create_runtime_hook_runner(
        runtime: &Arc<AgentRuntime>,
        deps: &AgentRuntimeDeps,
        session_id: &SessionId,
    ) -> Option<Arc<dyn HookRunner>> {
        let (hooks_enabled, hook_config, logger) = {
            let state = runtime.lock();
            (
                state
                    .config
                    .hooks
                    .as_ref()
                    .is_some_and(|hooks| hooks.enabled),
                state.config.hooks.clone(),
                state.logger.clone(),
            )
        };
        let hook_runner: Option<Arc<dyn HookRunner>> = match deps.hook_runner.clone() {
            Some(runner) => Some(runner),
            None => match deps.execution_port.clone() {
                Some(execution_port) if hooks_enabled || deps.workspace_hook_snapshot.is_some() => {
                    let emit_runtime = Arc::clone(runtime);
                    let cwd_runtime = Arc::clone(runtime);
                    create_configured_hook_runner(&ConfiguredHookRunnerOptions {
                        config: hook_config.unwrap_or_else(empty_runtime_hook_config),
                        emit_event: Some(Arc::new(move |event| {
                            let trace = current_or_root_trace(&emit_runtime);
                            append_event(&emit_runtime, event, &trace)
                        })),
                        execution_port,
                        get_working_directory: Arc::new(move || {
                            cwd_runtime.lock().working_directory.clone()
                        }),
                        logger: logger.clone(),
                        workspace_hook_admission: deps.workspace_hook_admission.clone(),
                        workspace_hook_snapshot: deps.workspace_hook_snapshot.clone(),
                    })
                }
                _ => None,
            },
        };

        let Some(mailbox) = deps.session_mailbox_port.clone() else {
            return hook_runner;
        };

        // `hookRunner ??= createInMemoryHookRunner(..)`; only this runner is registrable here
        // (deviation, module doc).
        let (hook_runner, registrable): (Arc<dyn HookRunner>, Option<Arc<InMemoryHookRunner>>) =
            match hook_runner {
                Some(runner) => (runner, None),
                None => {
                    let emit_runtime = Arc::clone(runtime);
                    let runner = Arc::new(InMemoryHookRunner::new(Some(HookRunnerOptions {
                        default_timeout_ms: None,
                        emit_event: Some(Arc::new(move |event| {
                            if is_stale_branch_runtime_task_event(&emit_runtime, &event) {
                                return Ok(());
                            }
                            let trace = current_or_root_trace(&emit_runtime);
                            append_event(&emit_runtime, event, &trace)
                        })),
                        hooks: None,
                        logger: logger.clone(),
                    })));
                    (runner.clone() as Arc<dyn HookRunner>, Some(runner))
                }
            };
        let steer_runtime = Arc::clone(runtime);
        for hook in
            create_session_mailbox_hook_registrations(SessionMailboxHookRegistrationsOptions {
                enqueue_pending_input: Some(Arc::new(
                    move |input: &str, trace_context: TraceContext| {
                        let result = steer_turn(
                            &steer_runtime,
                            SteerInputArg::Input(Box::new(TurnSteerInput {
                                model_selection_scope: None,
                                highspeed_fallback_selection: None,
                                input: input.to_string(),
                                input_id: None,
                                query_id: None,
                                expected_turn_id: trace_context.turn_id.clone(),
                                command_kind: None,
                                source: None,
                                input_presentation: None,
                                delivery: Some(TurnSteerDeliveryMode::Guide),
                                intent: None,
                                attachments: None,
                                pending_input_id: None,
                                trace_context: Some(trace_context.clone()),
                                tool_disallowlist: None,
                            })),
                        )?;
                        if let TurnSteerResult::Rejected { reason, .. } = result {
                            let logger = steer_runtime.lock().logger.clone();
                            if let Some(logger) = logger {
                                logger.warn(
                                    "Session mailbox input was not queued",
                                    Some(&trace_log_context(
                                        &trace_context,
                                        json!({
                                            "event": "session.mailbox.queue_rejected",
                                            "module": "core.runtime",
                                            "reason": reason,
                                            "status": "completed",
                                        }),
                                    )),
                                );
                            }
                        }
                        Ok(())
                    },
                )),
                mailbox,
                session_id: session_id.clone(),
            })
        {
            if let Some(register) = registrable.as_ref() {
                register.register(hook);
            }
        }
        Some(hook_runner)
    }

    /// The wire literal of a stop status (`BackgroundTaskControlStopResult.status` is a string).
    fn stop_status_literal(status: RuntimeBackgroundStopStatus) -> &'static str {
        match status {
            RuntimeBackgroundStopStatus::Running => "running",
            RuntimeBackgroundStopStatus::Completed => "completed",
            RuntimeBackgroundStopStatus::Failed => "failed",
            RuntimeBackgroundStopStatus::TimedOut => "timed_out",
            RuntimeBackgroundStopStatus::Cancelled => "cancelled",
            RuntimeBackgroundStopStatus::SpawnError => "spawn_error",
            RuntimeBackgroundStopStatus::Lost => "lost",
            RuntimeBackgroundStopStatus::Killed => "killed",
            RuntimeBackgroundStopStatus::Stopped => "stopped",
        }
    }

    /// `{ stopBackgroundTask: runtime.stopBackgroundTask.bind(runtime) }`: the port passes the
    /// original's `(taskId, options)` through; the two result shapes are the same object of the
    /// original, converted field by field.
    struct RuntimeBackgroundTaskControl {
        runtime: Arc<AgentRuntime>,
    }

    impl BackgroundTaskControlPort for RuntimeBackgroundTaskControl {
        fn stop_background_task(
            &self,
            task_id: &str,
            options: &BackgroundTaskControlStopOptions,
        ) -> Result<BackgroundTaskControlStopResult, ToolError> {
            let result = stop_background_task(
                &self.runtime,
                task_id,
                RuntimeBackgroundStopOptions {
                    initiator: options.initiator,
                    strict: Some(options.strict),
                    trace_context: options.trace_context.clone(),
                },
            )
            .map_err(|error| -> ToolError {
                match error {
                    RuntimeError::Thrown(ThrownError {
                        core: Some(core), ..
                    }) => core,
                    other => Box::new(create_core_error(
                        CoreErrorType::ToolExecutionFailed,
                        &other.message(),
                        None,
                    )),
                }
            })?;
            Ok(match result {
                RuntimeBackgroundStopResult::Ok {
                    command,
                    status,
                    task_id,
                    type_,
                    ..
                } => BackgroundTaskControlStopResult {
                    command,
                    ok: true,
                    reason: None,
                    status: Some(stop_status_literal(status).to_string()),
                    task_id,
                    type_: Some(type_.as_str().to_string()),
                },
                RuntimeBackgroundStopResult::Failed {
                    reason,
                    status,
                    task_id,
                    type_,
                } => BackgroundTaskControlStopResult {
                    command: None,
                    ok: false,
                    reason: Some(match reason.as_str() {
                        "background_task_cancel_not_supported" => {
                            BackgroundTaskControlStopFailure::CancelNotSupported
                        }
                        "background_task_not_found" => BackgroundTaskControlStopFailure::NotFound,
                        _ => BackgroundTaskControlStopFailure::NotRunning,
                    }),
                    status: status.map(|status| stop_status_literal(status).to_string()),
                    task_id,
                    type_: type_.map(|type_| type_.as_str().to_string()),
                },
            })
        }
    }

    /// `createRuntimeToolExecutor(runtime, deps, hookRunner)`.
    fn create_runtime_tool_executor(
        runtime: &Arc<AgentRuntime>,
        deps: &AgentRuntimeDeps,
        hook_runner: Option<Arc<dyn HookRunner>>,
    ) -> Arc<dyn ToolExecutor> {
        let browser_use_enabled = resolve_runtime_browser_use_enabled(runtime, deps);
        let session_mode_port = create_runtime_session_mode_port(runtime);
        let emit_runtime = Arc::clone(runtime);
        let should_runtime = Arc::clone(runtime);
        let skill_runtime = Arc::clone(runtime);
        let shell_runtime = Arc::clone(runtime);
        let cwd_runtime = Arc::clone(runtime);
        let set_cwd_runtime = Arc::clone(runtime);
        let root_runtime = Arc::clone(runtime);
        let memory_runtime = Arc::clone(runtime);
        let mode_runtime = Arc::clone(runtime);
        let deps_memory_root = deps.memory_root.clone();

        // `enqueueBackgroundTaskNotification: (n) => runtime.enqueueBackgroundTaskNotification(n)`.
        // The executor's command and the method's input are two Rust names for the same
        // TypeScript object: the fields are moved one to one. `originMeta` is one TypeScript
        // type with two Rust ports (zc-contracts session events, zc-shared protocol v4) of the
        // same wire shape; it crosses through its JSON form.
        let enqueue_background_task_notification: Option<EnqueueBackgroundTaskNotification> = {
            let enqueue_runtime = Arc::clone(runtime);
            Some(Arc::new(
                move |notification: crate::tool::executor::types::BackgroundTaskNotificationCommand| {
                    crate::runtime::methods::background_notifications::enqueue_background_task_notification(
                        &enqueue_runtime,
                        crate::runtime::internal_methods::BackgroundTaskNotificationInput {
                            origin_meta: notification.origin_meta.and_then(|meta| {
                                serde_json::to_value(meta)
                                    .and_then(serde_json::from_value)
                                    .ok()
                            }),
                            task_id: notification.task_id,
                            text: notification.text,
                            tool_name: notification.tool_name,
                            trace_context: notification.trace_context,
                        },
                    );
                },
            ))
        };

        let state = runtime.lock();
        let is_subagent_child = state.config.task_type == Some(SessionTaskType::SubagentChild);
        let options = ToolExecutorOptions {
            // PORTING.md section 7: telemetry is not ported.
            agent_telemetry: None,
            agent_telemetry_actor_kind: None,
            registry: state.registry.clone(),
            permission_service: state.permission_service.clone(),
            permission_broker: Some(state.permission_broker.clone()),
            emit_event: Arc::new(move |event| {
                let trace = current_or_root_trace(&emit_runtime);
                append_event(&emit_runtime, event, &trace)
            }),
            enqueue_background_task_notification,
            should_enqueue_background_task_notification: Some(Arc::new(move |input| {
                should_enqueue_runtime_background_task_notification(&should_runtime, input)
            })),
            session_id: state.session_id.clone(),
            turn_id: None,
            default_timeout_ms: None,
            permission_timeout_ms: state.config.permission_timeout_ms.map(|ms| ms as i64),
            logger: state.logger.clone(),
            background_task_control_port: Some(Arc::new(RuntimeBackgroundTaskControl {
                runtime: Arc::clone(runtime),
            })),
            execution_port: deps.execution_port.clone(),
            // R-T18-15: the host's lifecycle port, stated in the configuration.
            bash_background_lifecycle: state
                .config
                .bash_background_lifecycle
                .as_ref()
                .map(|port| port.0.clone()),
            browser_control_port: if browser_use_enabled {
                deps.browser_control_port.clone()
            } else {
                None
            },
            browser_documentation_root: if browser_use_enabled {
                state
                    .config
                    .runtime_features
                    .as_ref()
                    .and_then(|features| features.browser_documentation_root.clone())
            } else {
                None
            },
            file_system_port: deps.file_system_port.clone(),
            http_client_port: deps.http_client_port.clone(),
            image_processor_port: deps.image_processor_port.clone(),
            // Read's paged rendering and the PDF page count still need the host's port.
            pdf_document_port: deps.pdf_document_port.clone(),
            model: None,
            embedded_search_backend: state.config.embedded_search_backend.clone(),
            native_search_enhancements_enabled: state.config.native_search_enhancements_enabled,
            embedded_search_branch_enabled: state.config.embedded_search_branch_enabled,
            skill_port: deps.skill_port.clone(),
            subagent_port: state.subagent_port.clone(),
            coordinator_response_port: deps.coordinator_response_port.clone(),
            workflow_submit_port: deps.workflow_submit_port.clone(),
            workflow_escalate_port: deps.workflow_escalate_port.clone(),
            artifact_store: deps.artifact_store.clone(),
            automation_port: deps.automation_port.clone(),
            off_peak_port: deps.off_peak_port.clone(),
            topic_resource_port: deps.topic_resource_port.clone(),
            session_store: deps.session_store.clone(),
            session_mode_port: Some(session_mode_port),
            workflow_port: deps.workflow_port.clone(),
            dynamic_workflow_run_port: deps.dynamic_workflow_run_port.clone(),
            dynamic_workflow_snippet_port: deps.dynamic_workflow_snippet_port.clone(),
            model_catalog_port: deps.model_catalog_port.clone(),
            runtime_task_registry: Some(state.runtime_task_registry.clone()),
            read_file_state: Some(state.read_file_state.clone()),
            // The workflow skill gate: only when the session has the Skill tool.
            has_loaded_skill: deps.skill_port.as_ref().map(|_| {
                Arc::new(move |skill_name: &str| {
                    session_has_loaded_skill(
                        skill_runtime
                            .lock()
                            .message_history
                            .borrow_read_only_runtime_entries(),
                        skill_name,
                    )
                }) as Arc<dyn Fn(&str) -> bool + Send + Sync>
            }),
            subagent_background_bash_max_ms: if is_subagent_child {
                Some(normalize_subagent_background_bash_max_ms(
                    state
                        .config
                        .subagents
                        .as_ref()
                        .and_then(|subagents| subagents.background_bash_max_ms)
                        .map(|ms| ms as f64),
                ) as i64)
            } else {
                None
            },
            bash_shell_selection: None,
            get_bash_shell_selection: Some(Arc::new(move || {
                get_session_shell_selection_from_config(&shell_runtime.lock().config).cloned()
            })),
            working_directory: None,
            workspace_root: None,
            workspace_identity: state
                .config
                .workspace_identity
                .as_ref()
                .map(ToString::to_string),
            remote_session_id: state.config.remote_session_id.clone(),
            client_mode: state.config.client_mode,
            delivery_kind: state.config.delivery_kind,
            runtime_scope: Some(if is_subagent_child {
                ToolRuntimeScope::Subagent
            } else {
                ToolRuntimeScope::Main
            }),
            get_working_directory: Some(Arc::new(move || {
                cwd_runtime.lock().working_directory.clone()
            })),
            set_working_directory: Some(Arc::new(move |directory: &str| {
                set_working_directory(&set_cwd_runtime, directory);
                Ok(())
            })),
            get_workspace_root: Some(Arc::new(move || root_runtime.lock().workspace_root.clone())),
            get_memory_root: Some(Arc::new(move || {
                deps_memory_root.clone().or_else(|| {
                    let state = memory_runtime.lock();
                    resolve_enabled_project_memory_root(&state.config, &state.workspace_root)
                })
            })),
            trace_context: Some(state.root_trace_context.clone()),
            mode: None,
            get_mode: Some(Arc::new(move || {
                mode_runtime
                    .lock()
                    .config
                    .mode
                    .unwrap_or(CollaborationMode::Build)
            })),
            max_concurrency: state
                .config
                .tool_concurrency
                .as_ref()
                .and_then(|concurrency| concurrency.max_concurrency)
                .map(|value| value as usize),
            hook_runner,
        };
        drop(state);
        create_tool_executor(options)
    }

    /// `resolveRuntimeBrowserUseEnabled(runtime, deps)`.
    fn resolve_runtime_browser_use_enabled(
        runtime: &AgentRuntime,
        deps: &AgentRuntimeDeps,
    ) -> bool {
        runtime
            .lock()
            .config
            .runtime_features
            .as_ref()
            .and_then(|features| features.browser_use)
            == Some(true)
            && deps.browser_control_port.is_some()
    }

    /// `shouldEnqueueRuntimeBackgroundTaskNotification(runtime, input)`.
    fn should_enqueue_runtime_background_task_notification(
        runtime: &AgentRuntime,
        input: &BackgroundTaskNotificationPolicyInput,
    ) -> bool {
        let state = runtime.lock();
        if state.shutting_down {
            if let Some(logger) = state.logger.as_ref() {
                logger.info(
                    "Suppressed background task notification during runtime shutdown",
                    Some(&trace_log_context(
                        &input.trace_context,
                        json!({
                            "event": "runtime.background_task_notification.shutdown_suppressed",
                            "module": "core.runtime",
                            "taskId": input.task_id,
                            "taskStatus": input.status,
                            "toolName": input.tool_name,
                        }),
                    )),
                );
            }
            return false;
        }
        let registry_task = state.runtime_task_registry.get(&input.task_id);
        if !should_suppress_sealed_subagent_bash_notification(SealedSubagentBashNotificationInput {
            is_subagent_child_runtime: state.config.task_type
                == Some(SessionTaskType::SubagentChild),
            notification_sealed: state.background_task_notifications_sealed,
            registry_task: registry_task.as_ref(),
            tool_name: Some(input.tool_name.as_str()),
        }) {
            return true;
        }
        if let Some(logger) = state.logger.as_ref() {
            logger.info(
                "Suppressed sealed subagent background Bash notification",
                Some(&trace_log_context(
                    &input.trace_context,
                    json!({
                        "event": "runtime.background_task_notification.suppressed",
                        "module": "core.runtime",
                        "reason": state.background_task_notification_seal_reason,
                        "taskId": input.task_id,
                        "taskStatus": input.status,
                        "toolName": input.tool_name,
                    }),
                )),
            );
        }
        false
    }
}

/// `normalizeSubagentBackgroundBashMaxMs`.
pub fn normalize_subagent_background_bash_max_ms(value: Option<f64>) -> f64 {
    match value {
        Some(value) if value.is_finite() && value > 0.0 => value.trunc(),
        _ => DEFAULT_SUBAGENT_BACKGROUND_BASH_MAX_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Probe `lanes/t6/run3_probe.ts` (rows `normalize`): the original's text, type-stripped.
    #[test]
    fn normalizes_the_subagent_background_bash_max_ms() {
        let rows: [(Option<f64>, f64); 7] = [
            (None, 3_600_000.0),
            (Some(f64::NAN), 3_600_000.0),
            (Some(-1.0), 3_600_000.0),
            (Some(0.0), 3_600_000.0),
            (Some(1.9), 1.0),
            (Some(f64::INFINITY), 3_600_000.0),
            (Some(2500.7), 2500.0),
        ];
        for (value, expected) in rows {
            assert_eq!(
                normalize_subagent_background_bash_max_ms(value),
                expected,
                "{value:?}"
            );
        }
    }
}
