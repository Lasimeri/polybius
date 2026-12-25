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
//!
//! THE CLOSURES HOLD THE RUNTIME AS `Weak`: the runtime owns the hook runner and the executor
//! they live in, so an `Arc` there would be a circle and the runtime would never be freed (the
//! original has a collector). Each closure upgrades for the length of one call and can so be the
//! last owner. WHAT EACH ANSWERS ONCE THE RUNTIME IS GONE is the port's own, without a
//! counterpart in the original:
//! - an emitted event (executor, configured hooks, mailbox hooks), a steer of the mailbox and
//!   `setWorkingDirectory` fail: `RuntimeError` "The runtime of this session is gone";
//! - the stop of a background task fails with the same words, as `ToolExecutionFailed`;
//! - `shouldEnqueueBackgroundTaskNotification`: no; `enqueueBackgroundTaskNotification`: dropped;
//! - `hasLoadedSkill`: no; `getBashShellSelection`: none; `getMode`: `build`;
//! - `getMemoryRoot`: the root of the deps, else none;
//! - `getWorkingDirectory` (executor, configured hooks) and `getWorkspaceRoot`: the values the
//!   runtime was built with.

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
    use std::sync::{Arc, Weak};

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

    /// The runtime a closure works for; the port's own error when it is gone (module doc).
    fn living(runtime: &Weak<AgentRuntime>) -> Result<Arc<AgentRuntime>, RuntimeError> {
        runtime
            .upgrade()
            .ok_or_else(|| RuntimeError::new("The runtime of this session is gone"))
    }

    /// `createRuntimeHookRunner(runtime, deps, sessionId)`.
    fn create_runtime_hook_runner(
        runtime: &Arc<AgentRuntime>,
        deps: &AgentRuntimeDeps,
        session_id: &SessionId,
    ) -> Option<Arc<dyn HookRunner>> {
        let (hooks_enabled, hook_config, logger, built_cwd) = {
            let state = runtime.lock();
            (
                state
                    .config
                    .hooks
                    .as_ref()
                    .is_some_and(|hooks| hooks.enabled),
                state.config.hooks.clone(),
                state.logger.clone(),
                state.working_directory.clone(),
            )
        };
        let hook_runner: Option<Arc<dyn HookRunner>> = match deps.hook_runner.clone() {
            Some(runner) => Some(runner),
            None => match deps.execution_port.clone() {
                Some(execution_port) if hooks_enabled || deps.workspace_hook_snapshot.is_some() => {
                    let emit_runtime = runtime.weak();
                    let cwd_runtime = runtime.weak();
                    create_configured_hook_runner(&ConfiguredHookRunnerOptions {
                        config: hook_config.unwrap_or_else(empty_runtime_hook_config),
                        emit_event: Some(Arc::new(move |event| {
                            let runtime = living(&emit_runtime)?;
                            let trace = current_or_root_trace(&runtime);
                            append_event(&runtime, event, &trace)
                        })),
                        execution_port,
                        get_working_directory: Arc::new(move || match cwd_runtime.upgrade() {
                            Some(runtime) => runtime.lock().working_directory.clone(),
                            None => built_cwd.clone(),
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
                    let emit_runtime = runtime.weak();
                    let runner = Arc::new(InMemoryHookRunner::new(Some(HookRunnerOptions {
                        default_timeout_ms: None,
                        emit_event: Some(Arc::new(move |event| {
                            let runtime = living(&emit_runtime)?;
                            if is_stale_branch_runtime_task_event(&runtime, &event) {
                                return Ok(());
                            }
                            let trace = current_or_root_trace(&runtime);
                            append_event(&runtime, event, &trace)
                        })),
                        hooks: None,
                        logger: logger.clone(),
                    })));
                    (runner.clone() as Arc<dyn HookRunner>, Some(runner))
                }
            };
        let steer_runtime = runtime.weak();
        for hook in
            create_session_mailbox_hook_registrations(SessionMailboxHookRegistrationsOptions {
                enqueue_pending_input: Some(Arc::new(
                    move |input: &str, trace_context: TraceContext| {
                        let steer_runtime = living(&steer_runtime)?;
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
        runtime: Weak<AgentRuntime>,
    }

    impl BackgroundTaskControlPort for RuntimeBackgroundTaskControl {
        fn stop_background_task(
            &self,
            task_id: &str,
            options: &BackgroundTaskControlStopOptions,
        ) -> Result<BackgroundTaskControlStopResult, ToolError> {
            let result = living(&self.runtime)
                .and_then(|runtime| {
                    stop_background_task(
                        &runtime,
                        task_id,
                        RuntimeBackgroundStopOptions {
                            initiator: options.initiator,
                            strict: Some(options.strict),
                            trace_context: options.trace_context.clone(),
                        },
                    )
                })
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
        create_tool_executor(runtime_tool_executor_options(runtime, deps, hook_runner))
    }

    /// The options of [`create_runtime_tool_executor`], a function of its own so that a test can
    /// ask each closure.
    pub(super) fn runtime_tool_executor_options(
        runtime: &Arc<AgentRuntime>,
        deps: &AgentRuntimeDeps,
        hook_runner: Option<Arc<dyn HookRunner>>,
    ) -> ToolExecutorOptions {
        let browser_use_enabled = resolve_runtime_browser_use_enabled(runtime, deps);
        let session_mode_port = create_runtime_session_mode_port(runtime);
        let skill_runtime = runtime.weak();
        let shell_runtime = runtime.weak();

        // `enqueueBackgroundTaskNotification: (n) => runtime.enqueueBackgroundTaskNotification(n)`.
        // The executor's command and the method's input are two Rust names for the same
        // TypeScript object: the fields are moved one to one. `originMeta` is one TypeScript
        // type with two Rust ports (zc-contracts session events, zc-shared protocol v4) of the
        // same wire shape; it crosses through its JSON form.
        let enqueue_background_task_notification: Option<EnqueueBackgroundTaskNotification> = {
            let enqueue_runtime = runtime.weak();
            Some(Arc::new(
                move |notification: crate::tool::executor::types::BackgroundTaskNotificationCommand| {
                    let Some(runtime) = enqueue_runtime.upgrade() else {
                        return;
                    };
                    crate::runtime::methods::background_notifications::enqueue_background_task_notification(
                        &runtime,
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
        ToolExecutorOptions {
            // PORTING.md section 7: telemetry is not ported.
            agent_telemetry: None,
            agent_telemetry_actor_kind: None,
            registry: state.registry.clone(),
            permission_service: state.permission_service.clone(),
            permission_broker: Some(state.permission_broker.clone()),
            emit_event: Arc::new({
                let runtime = runtime.weak();
                move |event| {
                    let runtime = living(&runtime)?;
                    let trace = current_or_root_trace(&runtime);
                    append_event(&runtime, event, &trace)
                }
            }),
            enqueue_background_task_notification,
            should_enqueue_background_task_notification: Some(Arc::new({
                let runtime = runtime.weak();
                move |input| {
                    runtime.upgrade().is_some_and(|runtime| {
                        should_enqueue_runtime_background_task_notification(&runtime, input)
                    })
                }
            })),
            session_id: state.session_id.clone(),
            turn_id: None,
            default_timeout_ms: None,
            permission_timeout_ms: state.config.permission_timeout_ms.map(|ms| ms as i64),
            logger: state.logger.clone(),
            background_task_control_port: Some(Arc::new(RuntimeBackgroundTaskControl {
                runtime: runtime.weak(),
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
                    skill_runtime.upgrade().is_some_and(|runtime| {
                        session_has_loaded_skill(
                            runtime
                                .lock()
                                .message_history
                                .borrow_read_only_runtime_entries(),
                            skill_name,
                        )
                    })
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
                let runtime = shell_runtime.upgrade()?;
                get_session_shell_selection_from_config(&runtime.lock().config).cloned()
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
            get_working_directory: Some(Arc::new({
                let (runtime, built) = (runtime.weak(), state.working_directory.clone());
                move || match runtime.upgrade() {
                    Some(runtime) => runtime.lock().working_directory.clone(),
                    None => built.clone(),
                }
            })),
            set_working_directory: Some(Arc::new({
                let runtime = runtime.weak();
                move |directory: &str| {
                    set_working_directory(&*living(&runtime)?, directory);
                    Ok(())
                }
            })),
            get_workspace_root: Some(Arc::new({
                let (runtime, built) = (runtime.weak(), state.workspace_root.clone());
                move || match runtime.upgrade() {
                    Some(runtime) => runtime.lock().workspace_root.clone(),
                    None => built.clone(),
                }
            })),
            get_memory_root: Some(Arc::new({
                let (runtime, deps_memory_root) = (runtime.weak(), deps.memory_root.clone());
                move || {
                    deps_memory_root.clone().or_else(|| {
                        let runtime = runtime.upgrade()?;
                        let state = runtime.lock();
                        resolve_enabled_project_memory_root(&state.config, &state.workspace_root)
                    })
                }
            })),
            trace_context: Some(state.root_trace_context.clone()),
            mode: None,
            get_mode: Some(Arc::new({
                let runtime = runtime.weak();
                move || {
                    runtime
                        .upgrade()
                        .and_then(|runtime| runtime.lock().config.mode)
                        .unwrap_or(CollaborationMode::Build)
                }
            })),
            max_concurrency: state
                .config
                .tool_concurrency
                .as_ref()
                .and_then(|concurrency| concurrency.max_concurrency)
                .map(|value| value as usize),
            hook_runner,
        }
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
    use zc_contracts::errors::index::CoreErrorType;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::hooks::index::HooksRuntimeConfig;
    use zc_contracts::interfaces::execution_port::{
        ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    };
    use zc_contracts::interfaces::session_mailbox_port::{
        DrainUnreadInput, SessionMailboxEnvelope, SessionMailboxPort,
    };
    use zc_contracts::interfaces::session_port::{
        CollaborationMode, PortError, SessionEventSink, TurnInputIntentMetadata,
    };
    use zc_contracts::skills::index::{
        SkillContent, SkillDiscoverRequest, SkillLoadOutcome, SkillLoadRequest,
        SkillOperationOptions, SkillPort,
    };
    use zc_rt::CancelToken;

    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use super::on_tooling::runtime_tool_executor_options;
    use super::*;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::agent_runtime::test_support::{test_deps, test_runtime_with, test_trace};
    use crate::runtime::methods::events::{create_event, session_event_state_holds};
    use crate::runtime::methods::turn_model::{
        accept_submission_model_selection, turn_model_state_holds,
    };
    use crate::runtime::permission_grant_recovery::{
        UnpublishedPermissionGrant, unpublished_permission_grants_hold,
        unpublished_permission_grants_set,
    };
    use crate::runtime::types::{AgentRuntimeConfig, AgentRuntimeDeps};
    use crate::tool::executor::types::{
        BackgroundTaskNotificationCommand, BackgroundTaskNotificationPolicyInput,
    };
    use crate::tool::types::{BackgroundTaskControlStopOptions, ToolRuntimeScope};

    /// The three ports whose presence makes `initialize_runtime_tooling` build one more closure.
    struct Ports;

    impl ExecutionPort for Ports {
        fn run(
            &self,
            _request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            Err(PortError::failed("not run"))
        }
    }

    impl SessionMailboxPort for Ports {
        fn drain_unread(
            &self,
            _input: DrainUnreadInput,
            _cancel: &CancelToken,
        ) -> Result<Vec<SessionMailboxEnvelope>, PortError> {
            Ok(Vec::new())
        }
    }

    impl SkillPort for Ports {
        fn discover_skills(
            &self,
            _request: &SkillDiscoverRequest,
            _options: &SkillOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<SkillLoadOutcome, PortError> {
            Ok(SkillLoadOutcome {
                skills: Vec::new(),
                diagnostics: Vec::new(),
                total_discovered: 0,
            })
        }

        fn load_skill(
            &self,
            _request: &SkillLoadRequest,
            _options: &SkillOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<SkillContent, PortError> {
            Err(PortError::failed("no skill"))
        }
    }

    /// A configuration with one hook (without one no configured runner is built).
    fn hooks_on() -> AgentRuntimeConfig {
        let hooks: HooksRuntimeConfig = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "events": {"Stop": [{"hooks": [{"type": "process", "command": "x"}]}]},
            "maxOutputBytes": 32_768,
            "timeoutMs": 60_000,
        }))
        .expect("the hooks parse");
        AgentRuntimeConfig {
            hooks: Some(hooks),
            ..AgentRuntimeConfig::default()
        }
    }

    /// The port's own (the original has a collector): a runtime does not own itself, so the drop
    /// of its owner frees it. Each case builds other closures.
    #[test]
    fn a_runtime_has_one_owner_and_is_freed_with_it() {
        let cases: [(&str, AgentRuntimeConfig, AgentRuntimeDeps); 5] = [
            ("nothing", AgentRuntimeConfig::default(), test_deps()),
            (
                "a skill port",
                AgentRuntimeConfig::default(),
                AgentRuntimeDeps {
                    skill_port: Some(Arc::new(Ports)),
                    ..test_deps()
                },
            ),
            (
                "configured hooks",
                hooks_on(),
                AgentRuntimeDeps {
                    execution_port: Some(Arc::new(Ports)),
                    ..test_deps()
                },
            ),
            (
                "a mailbox",
                AgentRuntimeConfig::default(),
                AgentRuntimeDeps {
                    session_mailbox_port: Some(Arc::new(Ports)),
                    ..test_deps()
                },
            ),
            (
                "a mailbox and configured hooks",
                hooks_on(),
                AgentRuntimeDeps {
                    execution_port: Some(Arc::new(Ports)),
                    session_mailbox_port: Some(Arc::new(Ports)),
                    ..test_deps()
                },
            ),
        ];
        let owners = cases.map(|(name, config, deps)| {
            let runtime = test_runtime_with(config, deps);
            let owners = Arc::strong_count(&runtime);
            let weak = runtime.weak();
            drop(runtime);
            (name, owners, weak.upgrade().is_none())
        });
        assert_eq!(
            owners,
            [
                ("nothing", 1, true),
                ("a skill port", 1, true),
                ("configured hooks", 1, true),
                ("a mailbox", 1, true),
                ("a mailbox and configured hooks", 1, true),
            ]
        );
    }

    /// A sink that says when it is called and then waits, ten seconds at most, to be let go.
    struct Latch {
        entered: Mutex<Sender<()>>,
        released: Mutex<Receiver<()>>,
    }

    impl SessionEventSink for Latch {
        fn on_session_event(&self, _event: &SessionEvent) {
            self.entered.lock().unwrap().send(()).unwrap();
            let released = self.released.lock().unwrap();
            released.recv_timeout(LIMIT).expect("the test lets go");
        }
    }

    /// The hard limit of each wait below.
    const LIMIT: Duration = Duration::from_secs(10);

    /// Which of the process-wide maps hold an entry under an address: the grants, the
    /// aggregates, the admissions, the published selections, the pending persistence.
    fn maps_hold(address: usize) -> [bool; 5] {
        let [aggregates, pending] = session_event_state_holds(address);
        let [admissions, published] = turn_model_state_holds(address);
        let grants = unpublished_permission_grants_hold(address);
        [grants, aggregates, admissions, published, pending]
    }

    /// Fills the maps of the admissions and of the published selections.
    fn admit_a_model(runtime: &AgentRuntime) {
        let intent: TurnInputIntentMetadata = serde_json::from_value(serde_json::json!({
            "sourceCommandId": "c", "queueItemId": "q", "clientId": "l", "kind": "sendText",
            "modelSelection": {"providerId": "test", "modelId": "m"},
            "admissionSeq": 1, "admittedAt": 1, "requestedDelivery": "auto",
            "admittedDelivery": "startNow",
        }))
        .expect("the intent parses");
        accept_submission_model_selection(runtime, Some(&intent), &test_trace(), None)
            .expect("the selection is admitted");
    }

    /// The port's own: a closure in mid call is the last owner of its runtime. The `Drop` runs on
    /// its thread when the call ends, does not stand still, and clears the maps. The `Weak` kept
    /// here keeps the address from being given out again, so no other test can answer for it.
    #[test]
    fn a_closure_in_mid_call_can_be_the_last_owner() {
        let (entered, has_entered) = channel();
        let (release, released) = channel();
        let deps = AgentRuntimeDeps {
            event_sink: Some(Arc::new(Latch {
                entered: Mutex::new(entered),
                released: Mutex::new(released),
            })),
            ..test_deps()
        };
        let runtime = test_runtime_with(AgentRuntimeConfig::default(), deps);
        let emit = runtime_tool_executor_options(&runtime, &test_deps(), None).emit_event;
        let event = create_event(
            &runtime,
            SessionEventType::ModelStreaming,
            serde_json::json!({}),
            &test_trace(),
        );
        unpublished_permission_grants_set(
            &runtime,
            UnpublishedPermissionGrant {
                interaction_id: "i".to_string(),
                recover: Arc::new(|| Ok("i".to_string())),
            },
        );
        admit_a_model(&runtime);
        // A first event, let through, fills the map of the aggregates.
        release.send(()).unwrap();
        emit(event.clone()).expect("the first event is emitted");
        has_entered.recv_timeout(LIMIT).expect("the first call");
        let address = Arc::as_ptr(&runtime) as usize;
        let weak = runtime.weak();
        let (end, ended) = channel();
        let caller = std::thread::spawn(move || end.send(emit(event).is_ok()).unwrap());
        has_entered
            .recv_timeout(LIMIT)
            .expect("the call is in the sink");
        drop(runtime);
        assert_eq!(weak.strong_count(), 1, "the call alone owns the runtime");
        // A persistence is pending only while a borrowed runtime saves itself: none here.
        let before = maps_hold(address);
        assert_eq!(before, [true, true, true, true, false], "before the end");
        release.send(()).unwrap();
        assert_eq!(ended.recv_timeout(LIMIT), Ok(true), "the call ends well");
        caller.join().expect("the caller ends");
        assert_eq!(weak.strong_count(), 0, "the runtime is freed");
        assert_eq!(maps_hold(address), [false; 5], "the maps are cleared");
    }

    /// The port's own answers of the executor's closures once the runtime is gone: the list of
    /// the module doc, in its order.
    #[test]
    fn each_closure_answers_when_the_runtime_is_gone() {
        let deps = AgentRuntimeDeps {
            skill_port: Some(Arc::new(Ports)),
            memory_root: Some("/m".to_string()),
            ..test_deps()
        };
        let runtime = test_runtime_with(AgentRuntimeConfig::default(), test_deps());
        let options = runtime_tool_executor_options(&runtime, &deps, None);
        let event = create_event(
            &runtime,
            SessionEventType::ModelStreaming,
            serde_json::json!({}),
            &test_trace(),
        );
        let get_cwd = options.get_working_directory.expect("a closure");
        let set_cwd = options.set_working_directory.expect("a closure");
        let built = get_cwd();
        set_cwd("/work/probe/deeper").expect("the directory is set");
        assert_eq!(get_cwd(), "/work/probe/deeper");
        drop(runtime);

        const GONE: &str = "The runtime of this session is gone";
        let emitted = (options.emit_event)(event).expect_err("no runtime");
        assert_eq!(emitted.message(), GONE);
        assert_eq!(set_cwd("/x").expect_err("no runtime").message(), GONE);
        let stopped = options
            .background_task_control_port
            .expect("a port")
            .stop_background_task(
                "t",
                &BackgroundTaskControlStopOptions {
                    initiator: None,
                    strict: true,
                    trace_context: None,
                },
            )
            .expect_err("no runtime");
        assert_eq!(stopped.type_, CoreErrorType::ToolExecutionFailed);
        assert_eq!(stopped.message, GONE);
        let asks = options
            .should_enqueue_background_task_notification
            .expect("a closure");
        assert!(!asks(&BackgroundTaskNotificationPolicyInput {
            runtime_scope: ToolRuntimeScope::Main,
            status: "completed".to_string(),
            task_id: "t".to_string(),
            tool_name: "Bash".to_string(),
            trace_context: test_trace(),
        }));
        let enqueue = options
            .enqueue_background_task_notification
            .expect("a closure");
        enqueue(BackgroundTaskNotificationCommand {
            origin_meta: None,
            task_id: None,
            text: "dropped".to_string(),
            tool_name: None,
            trace_context: test_trace(),
        });
        assert!(!options.has_loaded_skill.expect("a closure")("alpha"));
        assert!(options.get_bash_shell_selection.expect("a closure")().is_none());
        assert_eq!(
            options.get_mode.expect("a closure")(),
            CollaborationMode::Build
        );
        let memory_root = options.get_memory_root.expect("a closure");
        assert_eq!(memory_root().as_deref(), Some("/m"));
        assert_eq!(get_cwd(), built);
        let workspace_root = options.get_workspace_root.expect("a closure");
        assert_eq!(workspace_root(), built);
    }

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
