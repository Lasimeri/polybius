//! Port of `apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts` (743 lines): the runtime
//! object, its construction, `closeBrowserSession`, `beginShutdown` and
//! `controlOffPeakExecution`. The merged interface (lines 399-741, the public method list) is
//! `impl AgentRuntime` in methods/index.rs (part 10), which delegates to the method files.
//!
//! Compiles (fifth run, step 2 of lanes/RUNTIME-CYCLE-2026-12-07.md): the struct
//! [`AgentRuntime`], [`AgentRuntimeGuard`], [`AgentRuntime::lock`] with its re-entry check,
//! `weak`, `control_off_peak_execution`, `begin_shutdown` (except its scheduler statement).
//!
//! `new` (the constructor) compiles (sixteenth run) with one statement gate (R-T10-12): the
//! `createWorkflowBlockedReminder` statement, WAITS ON
//! `methods::dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder`.
//!
//! Kept in place inside `#[cfg(any())]`, each with its WAITS ON:
//! - `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself
//!   gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skeleton).
//!
//! (The `memory_extraction_scheduler` statement of `begin_shutdown` is open: it compiles and
//! runs.)
//!
//! `impl Drop` compiles (ninth run): it forgets the runtime's entries of the three
//! process-wide maps (permission grants, session event state, turn model state: R-T10-1).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `AgentRuntime` owns `AgentRuntimeInternal` (the
//! original's fields, internal.rs) inside one mutex; [`AgentRuntime::lock`] is the only way in
//! and panics on re-entry from the same thread (rule 4: a bug, never an error path). The
//! runtime is shared as `Arc<AgentRuntime>`; `weak` is the original's `this` captured by the
//! closures the constructor hands out (executor callbacks, the reminder clock, the session
//! mode port), a `Weak` because the runtime owns those objects.
//!
//! Construction keeps the original's order. The statements run in two phases, because Rust
//! has no partially built object: phase 1 builds the state in the constructor's order; the
//! callees that only keep a reference to the runtime (`createWorkflowBlockedReminder`) get the
//! `Weak` from `Arc::new_cyclic`. Phase 2 runs, on the finished `Arc`, the four statements that
//! read the runtime while it is built, in their order: `createDefaultSubagentPort(deps)` (when
//! `deps.subagentPort` is absent), `initializeRuntimeTooling` (hook runner, executor),
//! `initializeMessageHistoryFromContext` with `contextInitialized = true` (when a context
//! builder is given), `startMcpStartup`. The fields phase 1 sets after the original's
//! `createDefaultSubagentPort` line (`dynamicWorkflowRunPort`, `modelCatalogPort`, `registry`,
//! `workspaceRoot`, `dynamicWorkflowToolsActivated`) are not read by that method (it reads
//! `config`, `getAgentDefinitions`, `logger`, `runtimeTaskRegistry` and lazily `appendEvent`,
//! `enqueueBackgroundTaskNotification`), so the earlier assignment is unobservable. `executor`
//! is `None` until phase 2, as the original's field is `undefined` until then.
//!
//! Not ported (PORTING.md section 7): `agentTelemetry` (`RuntimeTelemetryFacade`, telemetry);
//! `configureOffPeakRuntime` / `controlOffPeakExecution` (off-peak, a Z.ai account feature:
//! `controlOffPeakExecution` answers that off-peak execution is not available, and the
//! constructor keeps `deps.onOffPeakLifecycleEvent` unused). `now: () => Date` answers epoch
//! milliseconds.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Weak};

use zc_shared::off_peak_execution::{OffPeakControlParams, OffPeakControlResult};

use super::internal::AgentRuntimeInternal;
use super::types::RuntimeError;

use std::sync::Arc;
use zc_contracts::events::event_reducer::EventReducer;
#[cfg(any())]
use zc_contracts::interfaces::browser_control_port::{
    BrowserControlListInput, BrowserControlOptionalMethod,
};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::logging::logger::LogContext;
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, create_root_trace_context, trace_context_to_log_context,
};
#[cfg(any())]
use zc_rt::CancelToken;
use zc_rt::Clock;
use zc_shared::execution_state::{
    ExecutionPermissionMode, ExecutionStateInput, resolve_execution_state,
};
use zc_shared::zcode_protocol::index::DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY;

use super::command_queue::create_runtime_command_queue;
use super::model_selection::clone_model_selection;
use super::permission_grant_recovery::unpublished_permission_grants_delete;
use super::types::{
    AgentRuntimeConfig, AgentRuntimeDeps, MainTurnCacheHitAggregate, RuntimeTurnFileChangeMap,
};
use crate::agent::message_history::MessageHistoryImpl;
use crate::memory::recall::index::create_memory_recall_state;
use crate::permission::broker::create_deny_permission_broker;
use crate::permission::service::{PermissionService, default_permission_config};
use crate::runtime::helpers::runtime_tools::initialize_runtime_tooling;
use crate::runtime::methods::dynamic_workflow_activation::resolve_initial_dynamic_workflow_tools_activated;
use crate::runtime::methods::dynamic_workflow_blocked_reminder::create_workflow_blocked_reminder;
use crate::runtime_task::registry::InMemoryRuntimeTaskRegistry;
use crate::subagent::definitions::{
    create_agent_definitions_reader, create_turn_agent_definitions,
};
use crate::subagent::persistent_memory::project_persistent_agent_memory_tools;
use crate::subagent::profile::BuiltInSubagentModelSelectionOverrides;
#[cfg(any())]
use crate::tool::handlers::node_repl::dispose_node_repl_session;
use crate::tool::registry::create_tool_registry;
use crate::tool::scheduler::{ToolScheduler, ToolSchedulerOptions};
use crate::tool::types::ReadFileStateMap;

/// A process-wide token per thread, for the lock's re-entry self-check.
fn current_thread_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
    static TOKEN: Cell<u64> = const { Cell::new(0) };
    }
    TOKEN.with(|token| {
        if token.get() == 0 {
            token.set(NEXT.fetch_add(1, Ordering::Relaxed));
        }
        token.get()
    })
}

/// `AgentRuntime`.
pub struct AgentRuntime {
    /// The original's `this` for the closures the runtime hands out.
    weak: Weak<AgentRuntime>,
    /// The state (`AgentRuntimeInternal`), one lock per synchronous stretch.
    internal: Mutex<AgentRuntimeInternal>,
    /// The thread token of the lock's holder (0: free), for the re-entry self-check.
    holder: AtomicU64,
}

/// The guard [`AgentRuntime::lock`] returns; it releases the holder token when dropped.
pub struct AgentRuntimeGuard<'a> {
    guard: MutexGuard<'a, AgentRuntimeInternal>,
    holder: &'a AtomicU64,
}

impl std::ops::Deref for AgentRuntimeGuard<'_> {
    type Target = AgentRuntimeInternal;

    fn deref(&self) -> &AgentRuntimeInternal {
        &self.guard
    }
}

impl std::ops::DerefMut for AgentRuntimeGuard<'_> {
    fn deref_mut(&mut self) -> &mut AgentRuntimeInternal {
        &mut self.guard
    }
}

impl Drop for AgentRuntimeGuard<'_> {
    fn drop(&mut self) {
        self.holder.store(0, Ordering::Release);
    }
}

impl AgentRuntime {
    /// Locks the state for one synchronous stretch of the original.
    ///
    /// Panics when the calling thread already holds the lock: a method that awaits, calls back
    /// or calls another runtime method while it holds the lock breaks rule 4 of
    /// lanes/t5/STATUS.md section 2.
    pub fn lock(&self) -> AgentRuntimeGuard<'_> {
        let token = current_thread_token();
        assert_ne!(
            self.holder.load(Ordering::Acquire),
            token,
            "the runtime lock is never re-entered by the thread that holds it"
        );
        let guard = self
            .internal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.holder.store(token, Ordering::Release);
        AgentRuntimeGuard {
            guard,
            holder: &self.holder,
        }
    }

    /// The original's `this` as a weak reference, for closures the runtime hands out.
    pub fn weak(&self) -> Weak<AgentRuntime> {
        self.weak.clone()
    }

    /// `controlOffPeakExecution(input)`: off-peak execution is a Z.ai account feature without
    /// behaviour in this port (PORTING.md section 7).
    pub fn control_off_peak_execution(
        &self,
        _input: OffPeakControlParams,
    ) -> Result<OffPeakControlResult, RuntimeError> {
        Err(RuntimeError::new("Off-peak execution is not available"))
    }

    /// `new AgentRuntime(sessionId, config, deps)`: `Err` where the original's constructor
    /// throws (a context builder given in `deps` whose `build()` fails). WAITS ON (module
    /// text).
    pub fn new(
        session_id: SessionId,
        config: AgentRuntimeConfig,
        mut deps: AgentRuntimeDeps,
    ) -> Result<Arc<AgentRuntime>, RuntimeError> {
        // 3.12.2: old hosts and internal callers may still pass legacy; this version's runtime,
        // logs and subagents use only preflight.
        let mut runtime_config = AgentRuntimeConfig {
            model_context_budget_strategy: Some(DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY),
            ..config.clone()
        };
        let execution_state = resolve_execution_state(
            &ExecutionStateInput {
                mode: config.mode.map(|mode| mode.as_str().to_string()),
                plan_enabled: config.plan_enabled,
            },
            None,
        );
        // `Object.assign(this.config, resolveExecutionState(config))`: the resolved permission
        // mode is one of the config's collaboration modes (never `plan`).
        runtime_config.mode = Some(match execution_state.mode {
            ExecutionPermissionMode::Build => CollaborationMode::Build,
            ExecutionPermissionMode::Edit => CollaborationMode::Edit,
            ExecutionPermissionMode::Yolo => CollaborationMode::Yolo,
            ExecutionPermissionMode::Guarded => CollaborationMode::Guarded,
            ExecutionPermissionMode::Auto => CollaborationMode::Auto,
        });
        runtime_config.plan_enabled = Some(execution_state.plan_enabled);
        let definitions = Arc::new(create_turn_agent_definitions(
            deps.get_agent_definitions.clone().unwrap_or_else(|| {
                let subagents = runtime_config.subagents.as_ref();
                let overrides = subagents
                    .and_then(|subagents| subagents.built_in_model_selection_overrides.as_ref())
                    .map(|overrides| BuiltInSubagentModelSelectionOverrides {
                        general_purpose: overrides.general_purpose.clone(),
                        explore: overrides.explore.clone(),
                    });
                create_agent_definitions_reader(
                    subagents
                        .and_then(|subagents| subagents.profiles.as_deref())
                        .unwrap_or(&[]),
                    overrides.as_ref(),
                )
            }),
            deps.load_agent_definitions.clone(),
        ));
        // The snapshot a host loads every turn replaces the startup config; the Memory tools are
        // completed at the one read exit, so that a subagent with a persistent memory prompt also
        // has Write and Edit, and the original config is never written back.
        let memory_config = runtime_config.memory.clone();
        let get_definitions = Arc::clone(&definitions);
        let get_agent_definitions: crate::subagent::definitions::GetAgentDefinitions =
            Arc::new(move || {
                project_persistent_agent_memory_tools(get_definitions.get(), memory_config.as_ref())
            });
        let prepare_definitions = Arc::clone(&definitions);
        let prepare_agent_definitions: super::internal::PrepareAgentDefinitions =
            Arc::new(move |input| {
                prepare_definitions
                    .prepare(&input.signal, &input.trace_context)
                    .map_err(|error| RuntimeError::new(error.to_string()))
            });
        let permission_service = deps
            .permission_service
            .clone()
            .unwrap_or_else(|| Arc::new(PermissionService::new(default_permission_config())));
        let permission_broker = deps
            .permission_broker
            .clone()
            .unwrap_or_else(create_deny_permission_broker);
        let tool_scheduler = deps.tool_scheduler.clone().unwrap_or_else(|| {
            Arc::new(ToolScheduler::new(Some(ToolSchedulerOptions {
                max_concurrency: runtime_config
                    .tool_concurrency
                    .as_ref()
                    .and_then(|concurrency| concurrency.max_concurrency)
                    .map(|max_concurrency| max_concurrency as usize),
                read_only_tools: None,
            })))
        });
        let root_trace_context = deps.trace_context.clone().unwrap_or_else(|| {
            create_root_trace_context(CreateRootTraceContextOptions {
                session_id: Some(session_id.clone()),
                ..CreateRootTraceContextOptions::default()
            })
        });
        let app_version = deps
            .app_version
            .clone()
            .unwrap_or_else(|| "0.0.0".to_string());
        let logger = deps.logger.as_ref().map(|logger| {
            let mut context: LogContext = trace_context_to_log_context(&root_trace_context);
            context.module = Some("core.runtime".to_string());
            logger.child(&context)
        });
        let mut event_sinks = Vec::new();
        if let Some(event_sink) = deps.event_sink.clone() {
            event_sinks.push(event_sink);
        }
        let now = deps.now.clone().unwrap_or_else(|| {
            Arc::new(|| zc_rt::SystemClock::new().wall_ms()) as Arc<dyn Fn() -> i64 + Send + Sync>
        });
        let is_remote_workspace = deps
            .is_remote_workspace
            .clone()
            .unwrap_or_else(|| Arc::new(|| false) as Arc<dyn Fn() -> bool + Send + Sync>);
        // A missing selection of an old session must not block the history restore; no default
        // model is made here.
        let session_model_selection = config.model_selection.as_ref().map(clone_model_selection);
        let working_directory = config
            .working_directory
            .clone()
            .unwrap_or_else(|| ".".to_string());
        let branch_generation = 0;
        let runtime_task_registry = deps
            .runtime_task_registry
            .clone()
            .unwrap_or_else(|| Arc::new(InMemoryRuntimeTaskRegistry::new()));
        runtime_task_registry.set_active_branch_generation(branch_generation);
        let registry = deps
            .tool_registry
            .clone()
            .unwrap_or_else(create_tool_registry);
        let workspace_root = working_directory.clone();
        // Must precede the tool assembly: the rollout gate of registerRuntimeBuiltInTools reads
        // this state.
        let dynamic_workflow_tools_activated =
            resolve_initial_dynamic_workflow_tools_activated(&runtime_config);
        let context_builder = deps.context_builder.take();

        let runtime = Arc::new_cyclic(|weak: &Weak<AgentRuntime>| AgentRuntime {
            weak: weak.clone(),
            holder: AtomicU64::new(0),
            internal: Mutex::new(AgentRuntimeInternal {
                session_id: session_id.clone(),
                turn_number: 0,
                config: runtime_config,
                permission_service,
                permission_broker,
                tool_scheduler,
                event_reducer: EventReducer::new(),
                event_store: Arc::clone(&deps.event_store),
                root_trace_context,
                app_version,
                logger,
                event_sinks,
                now,
                is_remote_workspace,
                registry,
                executor: None,
                hook_runner: None,
                workspace_hook_admission: None,
                model_factory: Arc::clone(&deps.model_factory),
                model_io_dir: deps.model_io_dir.clone(),
                provider_runtime_headers_port: deps.provider_runtime_headers_port.clone(),
                browser_control_port: deps.browser_control_port.clone(),
                model_request_admission: deps.model_request_admission.clone(),
                session_model_selection,
                message_history: Box::new(MessageHistoryImpl::new()),
                read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
                cached_tools: None,
                dynamic_workflow_tools_activated,
                dynamic_workflow_activation_source: None,
                context_builder: None,
                context_initialized: false,
                context_source_snapshot: None,
                latest_context_build_result: None,
                memory_root: None,
                memory_index_content: None,
                memory_recall_state: create_memory_recall_state(),
                memory_recall_prefetch: None,
                memory_extraction_scheduler: None,
                memory_dream_last_scan_at_ms: 0,
                pending_memory_update: None,
                context_source_port: deps.context_source_port.clone(),
                skill_port: deps.skill_port.clone(),
                mcp_port: deps.mcp_port.clone(),
                mcp_startup_promise: None,
                residency_blocking_work_count: 0,
                mcp_initialized: false,
                mcp_tools_registered: false,
                registered_mcp_tool_names: None,
                mcp_tools_signature: None,
                mcp_tool_list_revision: None,
                subagent_port: deps.subagent_port.clone(),
                get_agent_definitions,
                prepare_agent_definitions,
                dynamic_workflow_run_port: deps.dynamic_workflow_run_port.clone(),
                // The catalog the GUI "configuration" resolves subagent models with (the same port
                // the tool context gets).
                model_catalog_port: deps.model_catalog_port.clone(),
                runtime_task_registry,
                // `this.workflowBlockedReminder = createWorkflowBlockedReminder(runtime)` is the
                // first statement of phase 2 (the field is unset until then, as in the original).
                workflow_blocked_reminder: None,
                branch_generation,
                artifact_store: deps.artifact_store.clone(),
                execution_port: deps.execution_port.clone(),
                file_system_port: deps.file_system_port.clone(),
                image_processor_port: deps.image_processor_port.clone(),
                pdf_document_port: deps.pdf_document_port.clone(),
                skill_load_outcome: None,
                working_directory,
                workspace_root,
                session_store: deps.session_store.clone(),
                session_mailbox_port: deps.session_mailbox_port.clone(),
                session_persisted: false,
                needs_plan_mode_exit_reminder: false,
                latest_conversation_message_id: None,
                latest_assistant_message_id: None,
                latest_assistant_turn_id: None,
                main_turn_cache_hit_aggregate: MainTurnCacheHitAggregate {
                    request_count: 0,
                    total_input_tokens: 0,
                    total_cache_read_tokens: 0,
                    total_cache_write_tokens: 0,
                },
                current_turn_file_changes: RuntimeTurnFileChangeMap::default(),
                last_assistant_completed_at_ms: None,
                last_emitted_local_date: None,
                auto_compact_consecutive_failures: 0,
                runtime_command_queue: create_runtime_command_queue(),
                runtime_command_drain_active: false,
                active_foreground_execution: None,
                foreground_promotion_lease: None,
                active_turn: None,
                active_turn_start_reservation: None,
                pending_input_sequence: 0,
                pending_input_reservations: Vec::new(),
                permission_full_access_pending: None,
                pending_input_drains: None,
                last_permission_grant_id: None,
                applied_permission_grants: std::collections::HashSet::new(),
                queue_auto_drain: true,
                queue_external_drain_active: false,
                shutting_down: false,
                background_task_notifications_sealed: false,
                background_task_notification_seal_reason: None,
                pending_model_change_timeline: None,
                session_start_hook_ran: false,
                session_title_generation_attempted: false,
            }),
        });

        // Phase 2, in the constructor's order.
        runtime.lock().workflow_blocked_reminder = Some(Arc::new(
            create_workflow_blocked_reminder(runtime.weak(), Arc::new(zc_rt::SystemClock::new())),
        ));
        if deps.subagent_port.is_none() {
            let subagent_port =
                crate::runtime::methods::subagent::on_runtime::create_default_subagent_port(
                    &runtime, &deps,
                );
            runtime.lock().subagent_port = subagent_port;
        }
        // initializeRuntimeTooling(runtime, deps, sessionId) returns { executor, hookRunner }
        // (lane t6's `RuntimeTooling`); the executor inside it is
        // `crate::tool::executor::impl_::create_tool_executor(ToolExecutorOptions)` (lane t7),
        // coerced to `Arc<dyn ToolExecutor>`.
        let tooling = initialize_runtime_tooling(&runtime, &deps, &session_id);
        {
            let mut internal = runtime.lock();
            internal.hook_runner = tooling.hook_runner;
            internal.workspace_hook_admission = deps.workspace_hook_admission.clone();
            internal.executor = Some(tooling.executor);
        }

        if let Some(context_builder) = context_builder {
            let root_trace_context = runtime.lock().root_trace_context.clone();
            runtime.lock().context_builder = Some(context_builder.clone());
            crate::runtime::methods::context::initialize_message_history_from_context(
                &runtime,
                &context_builder,
                &root_trace_context,
            )?;
            runtime.lock().context_initialized = true;
        }
        let root_trace_context = runtime.lock().root_trace_context.clone();
        crate::runtime::methods::mcp::start_mcp_startup(&runtime, &root_trace_context);
        Ok(runtime)
    }

    /// `closeBrowserSession()`. WAITS ON `dispose_node_repl_session`
    /// (tool/handlers/node_repl.rs, skeleton).
    #[cfg(any())]
    pub fn close_browser_session(&self) {
        self.begin_shutdown();
        let (session_id, browser_control_port, root_trace_context, logger) = {
            let internal = self.lock();
            (
                internal.session_id.clone(),
                internal.browser_control_port.clone(),
                internal.root_trace_context.clone(),
                internal.logger.clone(),
            )
        };
        dispose_node_repl_session(&session_id);
        let Some(browser_control_port) = browser_control_port
            .filter(|port| port.implements(BrowserControlOptionalMethod::CloseSession))
        else {
            return;
        };
        if let Err(error) = browser_control_port.close_session(
            &BrowserControlListInput {
                session_id: session_id.to_string(),
                turn_id: None,
                trace_context: Some(root_trace_context),
            },
            &CancelToken::new(),
        ) {
            // A failed browser backend cleanup must not block the main close chain of
            // execution, MCP and the session store.
            if let Some(logger) = logger {
                let mut context = LogContext::default();
                context.extra.insert(
                    "error".to_string(),
                    serde_json::Value::String(error.to_string()),
                );
                context.event = Some("browser.session_cleanup.failed".to_string());
                logger.warn("Browser session cleanup failed", Some(&context));
            }
        }
    }

    /// `beginShutdown()`.
    pub fn begin_shutdown(&self) {
        let workflow_blocked_reminder = {
            let mut internal = self.lock();
            // ExecutionPort.close() settles background Bash as cancelled; a teardown terminal
            // event must not wake the model again and race the session store that closes next.
            internal.shutting_down = true;
            internal.workflow_blocked_reminder.clone()
        };
        // For the same reason: the session is closing, the reminder clock must not wake a turn
        // when it is due.
        if let Some(reminder) = workflow_blocked_reminder {
            reminder.stop();
        }
        // The process lives on after one session closes, so this runtime's extraction must be
        // stopped first, not only abandoned after a timeout.
        {
            let memory_extraction_scheduler = self.lock().memory_extraction_scheduler.clone();
            if let Some(scheduler) = memory_extraction_scheduler {
                scheduler.shutdown();
            }
        }
    }
}

/// The tests' fixture: the original's `createTestAgentRuntime` (core/tests/test-agent-runtime.ts)
/// over `createTestSessionEventStore()` (an unbounded in-memory store) and
/// `createTestModelFactory({})`, with no session store and no port. Every test over the runtime
/// is built on `test_runtime`; the values it starts from are pinned by
/// `lanes/t5/runtime_tests_probe.ts` (run 2026-12-08: model `test/default-runtime-model`,
/// properties and option specs as printed there).
#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use serde_json::json;
    use zc_contracts::events::in_memory_session_event_store::{
        InMemorySessionEventStore, InMemorySessionEventStoreOptions,
        InMemorySessionEventStoreRetention,
    };
    use zc_contracts::events::session_event_retention::SessionEventRetentionMode;
    use zc_contracts::interfaces::shared::{SessionId, create_session_id};
    use zc_contracts::model::index::{
        ModelErrorCode, ModelId, ModelProtocolError, ModelProviderId, create_model_id,
        create_model_provider_id,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        Model, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties, ModelRequest,
        ModelResult,
    };
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_shared::model_selection::ModelSelection;

    use super::AgentRuntime;
    use crate::runtime::types::{AgentRuntimeConfig, AgentRuntimeDeps, RuntimeModelFactory};

    /// The uuid the probe gives `createSessionId`; the id is `sess_` + it.
    pub(crate) const TEST_SESSION_UUID: &str = "00000000-0000-4000-8000-000000000001";
    /// `workingDirectory` of every probe runtime (a string only, never a real directory).
    pub(crate) const TEST_WORKING_DIRECTORY: &str = "/work/probe";

    /// `createTestRuntimeModel({})` as the probe printed it. Its `generateText` is missing in
    /// the original (calling it throws); here it answers an error.
    pub(crate) struct TestRuntimeModel {
        provider_id: ModelProviderId,
        model_id: ModelId,
        properties: ModelProperties,
        option_specs: ModelOptionSpecs,
        options: ModelOptions,
    }

    impl TestRuntimeModel {
        pub(crate) fn new(selection: &ModelSelection) -> TestRuntimeModel {
            TestRuntimeModel {
                provider_id: create_model_provider_id(&selection.provider_id)
                    .expect("the fixture's provider id is valid"),
                model_id: create_model_id(&selection.model_id)
                    .expect("the fixture's model id is valid"),
                properties: serde_json::from_value(json!({
                    "requiresMfjsToolSchema": false,
                    "contextWindow": 200000,
                    "inputFormat": {
                        "supportsText": true,
                        "supportsImage": true,
                        "supportsVideo": true,
                        "supportsAudio": false,
                        "supportsPdf": true
                    },
                    "outputFormat": { "supportsText": true },
                    "supportsToolCall": true,
                    "supportsJsonSchemaOutput": true,
                    "supportsNativeWebSearch": false,
                    "supportsMidConversationSystem": false
                }))
                .expect("the probe's properties parse"),
                // `map` is a field of the Rust mirror only (the original's specs carry none).
                option_specs: serde_json::from_value(json!({
                    "reasoningLevel": { "values": ["low", "high"], "map": "" },
                    "maxOutputTokens": { "max": 32000, "map": "" }
                }))
                .expect("the probe's option specs parse"),
                options: serde_json::from_value(json!({
                    "maxOutputTokens": 32000,
                    "reasoningLevel": "high"
                }))
                .expect("the probe's options parse"),
            }
        }
    }

    impl Model for TestRuntimeModel {
        fn provider_id(&self) -> &ModelProviderId {
            &self.provider_id
        }
        fn model_id(&self) -> &ModelId {
            &self.model_id
        }
        fn properties(&self) -> &ModelProperties {
            &self.properties
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            &self.option_specs
        }
        fn options(&self) -> &ModelOptions {
            &self.options
        }
        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
            Box::new(TestRuntimeModel {
                provider_id: self.provider_id.clone(),
                model_id: self.model_id.clone(),
                properties: self.properties,
                option_specs: self.option_specs.clone(),
                options: options.unwrap_or_else(|| self.options.clone()),
            })
        }
        fn generate_text(
            &self,
            _request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            Err(ModelProtocolError::new(
                ModelErrorCode::InvalidModelRequest,
                "the test model has no generateText",
                None,
            ))
        }
        fn stream_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            self.generate_text(request, invocation)
                .map(|_| unreachable_stream())
        }
    }

    fn unreachable_stream() -> Box<dyn ModelEventStream> {
        panic!("generate_text of the test model never succeeds")
    }

    /// `createTestModelFactory({})`.
    pub(crate) fn test_model_factory() -> RuntimeModelFactory {
        Arc::new(|input| Ok(Arc::new(TestRuntimeModel::new(&input.selection)) as Arc<dyn Model>))
    }

    /// `createTestSessionEventStore()` and no other dependency.
    pub(crate) fn test_deps() -> AgentRuntimeDeps {
        AgentRuntimeDeps {
            get_agent_definitions: None,
            load_agent_definitions: None,
            agent_telemetry: None,
            agent_telemetry_causation: None,
            agent_telemetry_causation_mode: None,
            app_version: None,
            event_store: Arc::new(InMemorySessionEventStore::new(
                InMemorySessionEventStoreOptions {
                    retention: Some(InMemorySessionEventStoreRetention::Mode(
                        SessionEventRetentionMode::Unbounded,
                    )),
                    now: None,
                },
            )),
            session_store: None,
            session_mailbox_port: None,
            model_factory: test_model_factory(),
            resolve_effective_model_selection: None,
            model_io_dir: None,
            provider_runtime_headers_port: None,
            permission_service: None,
            permission_broker: None,
            tool_scheduler: None,
            tool_registry: None,
            tool_executor: None,
            hook_runner: None,
            workspace_hook_admission: None,
            workspace_hook_snapshot: None,
            execution_port: None,
            browser_control_port: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            skill_port: None,
            mcp_port: None,
            subagent_port: None,
            coordinator_response_port: None,
            workflow_submit_port: None,
            workflow_submit_schema: None,
            workflow_escalate_port: None,
            model_request_admission: None,
            on_off_peak_lifecycle_event: None,
            workflow_port: None,
            dynamic_workflow_run_port: None,
            dynamic_workflow_snippet_port: None,
            model_catalog_port: None,
            runtime_task_registry: None,
            artifact_store: None,
            automation_port: None,
            off_peak_port: None,
            topic_resource_port: None,
            context_source_port: None,
            event_sink: None,
            logger: None,
            trace_context: None,
            context_builder: None,
            now: None,
            is_remote_workspace: None,
            memory_root: None,
        }
    }

    /// `createTestAgentRuntime(createSessionId(TEST_SESSION_UUID), { workingDirectory:
    /// "/work/probe", ...config }, { eventStore: createTestSessionEventStore() })`: the
    /// fixture's default selection `test/default-runtime-model` unless `config` names one.
    pub(crate) fn test_runtime(config: AgentRuntimeConfig) -> Arc<AgentRuntime> {
        test_runtime_with(config, test_deps())
    }

    /// [`test_runtime`] over the given dependencies.
    pub(crate) fn test_runtime_with(
        config: AgentRuntimeConfig,
        deps: AgentRuntimeDeps,
    ) -> Arc<AgentRuntime> {
        let config = AgentRuntimeConfig {
            working_directory: config
                .working_directory
                .clone()
                .or_else(|| Some(TEST_WORKING_DIRECTORY.to_string())),
            model_selection: config.model_selection.clone().or_else(|| {
                Some(ModelSelection {
                    provider_id: "test".to_string(),
                    model_id: "default-runtime-model".to_string(),
                    options: None,
                })
            }),
            ..config
        };
        AgentRuntime::new(test_session_id(), config, deps)
            .expect("the fixture's runtime is constructed")
    }

    /// `createSessionId(TEST_SESSION_UUID)`.
    pub(crate) fn test_session_id() -> SessionId {
        create_session_id(Some(TEST_SESSION_UUID))
    }

    /// `{ traceId: "trace-1", turnId: "turn-1" }`, the trace context the probe passes.
    pub(crate) fn test_trace() -> TraceContext {
        serde_json::from_value(json!({ "traceId": "trace-1", "turnId": "turn-1" }))
            .expect("the probe's trace context parses")
    }
}

/// The original's `WeakMap` entries of this runtime go with it
/// (permission_grant_recovery.rs, methods/events.rs, methods/turn_model.rs: R-T10-1).
///
/// THE CLEARING STAYS HERE: the maps are keyed by the runtime's ADDRESS, and an address can be
/// given out again once a runtime is freed; without it a later runtime would find the entries of
/// an earlier one. It can run on any thread, also on that of a closure in mid call which was the
/// last owner: each lock is held for one statement, and no holder of one calls out under it.
impl Drop for AgentRuntime {
    fn drop(&mut self) {
        unpublished_permission_grants_delete(self);
        crate::runtime::methods::events::session_event_state_delete(self);
        crate::runtime::methods::turn_model::turn_model_state_delete(self);
    }
}

/// The session store fake of the runtime tests (it needs no constructed runtime, so it
/// compiles now); `test_support` tests hand `new_port()` to `AgentRuntimeDeps.session_store`.
#[cfg(test)]
pub(crate) mod test_session_store {
    use std::sync::{Arc, Mutex};

    use serde_json::json;
    use zc_contracts::interfaces::permission_port::PermissionRuleset;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::session_store_port::{
        AccountTargetUsageInput, AppUsageQueryInput, AppUsageQueryResult, CopyFrom,
        CreateSessionInput, CreateTargetInput, ListSessionsInput, MessageInfo, MessagePart,
        MessageWithParts, ModelUsageRecord, RevertSummary, SessionEntryInfo, SessionInfo,
        SessionRevert, SessionStoreOptionalMethod, SessionStorePort, SessionTaskType,
        SetTargetInput, TaskUsageQueryInput, TaskUsageQueryResult, ToolUsageRecord,
        TurnUsageRecord, UpdateSessionInput, UsageStorePort,
    };
    use zc_contracts::interfaces::shared::{MessageId, PartId, ProjectId, SessionId};
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;
    use zc_json::Maybe;

    /// Port of `tests/subagent-test-store.ts` (`createRecordingSubagentSessionStore`), the
    /// original's in-memory session store of its runtime tests. The maps are keyed as there;
    /// a part's `messageID` and `id` are read from its JSON form (the Rust part is an enum).
    /// Every method the original's store does not have answers `unused`, as the original
    /// would throw `is not a function`. `Date.now()` is the wall clock.
    #[derive(Default)]
    pub(crate) struct RecordingSessionStore {
        sessions: Mutex<Vec<SessionInfo>>,
        entries: Mutex<Vec<SessionEntryInfo>>,
        messages_by_session: Mutex<Vec<MessageInfo>>,
        parts_by_message: Mutex<Vec<MessagePart>>,
        permissions_by_project: Mutex<Vec<(ProjectId, PermissionRuleset)>>,
        todos_by_session: Mutex<Vec<(SessionId, Vec<TodoItem>)>>,
        tool_usage_records: Mutex<Option<Vec<ToolUsageRecord>>>,
        /// The original store has `saveSessionEntry` and `sessionEntries`; a store made with
        /// `new_port` answers them as absent (the original store with both deleted), one made
        /// with `new_port_with_session_entries` as present.
        session_entry_methods: bool,
    }

    fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    fn unused<T>(name: &str) -> Result<T, PortError> {
        Err(PortError::failed(format!("store.{name} is not a function")))
    }

    fn now_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0)
    }

    fn part_key(part: &MessagePart, key: &str) -> String {
        serde_json::to_value(part)
            .ok()
            .and_then(|value| value.get(key).and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_default()
    }

    impl RecordingSessionStore {
        /// The recorded store behind the port type the runtime holds.
        pub(crate) fn new_port() -> (Arc<RecordingSessionStore>, Arc<dyn SessionStorePort>) {
            let store = Arc::new(RecordingSessionStore::default());
            let port: Arc<dyn SessionStorePort> = store.clone();
            (store, port)
        }

        /// [`Self::new_port`] whose `implements` answers `saveSessionEntry` and `sessionEntries`
        /// as present, as the original store has them.
        pub(crate) fn new_port_with_session_entries()
        -> (Arc<RecordingSessionStore>, Arc<dyn SessionStorePort>) {
            let store = Arc::new(RecordingSessionStore {
                session_entry_methods: true,
                ..RecordingSessionStore::default()
            });
            let port: Arc<dyn SessionStorePort> = store.clone();
            (store, port)
        }

        /// [`Self::new_port`] with the usage half switched on (`as_usage_store` answers it).
        pub(crate) fn new_usage_port() -> (Arc<RecordingSessionStore>, Arc<dyn SessionStorePort>) {
            let store = Arc::new(RecordingSessionStore {
                tool_usage_records: Mutex::new(Some(Vec::new())),
                ..RecordingSessionStore::default()
            });
            let port: Arc<dyn SessionStorePort> = store.clone();
            (store, port)
        }

        /// The tool usage records upserted so far (empty for a store without the usage half).
        pub(crate) fn tool_usage_records(&self) -> Vec<ToolUsageRecord> {
            locked(&self.tool_usage_records).clone().unwrap_or_default()
        }
    }

    impl SessionStorePort for RecordingSessionStore {
        fn implements(&self, method: SessionStoreOptionalMethod) -> bool {
            self.session_entry_methods
                && matches!(
                    method,
                    SessionStoreOptionalMethod::SaveSessionEntry
                        | SessionStoreOptionalMethod::SessionEntries
                )
        }
        fn save_session_entry(&self, entry: &SessionEntryInfo) -> Result<(), PortError> {
            let mut entries = locked(&self.entries);
            match entries.iter_mut().find(|existing| existing.id == entry.id) {
                Some(existing) => *existing = entry.clone(),
                None => entries.push(entry.clone()),
            }
            Ok(())
        }
        fn session_entries(
            &self,
            session_id: &SessionId,
            type_: Option<&str>,
        ) -> Result<Vec<SessionEntryInfo>, PortError> {
            Ok(locked(&self.entries)
                .iter()
                .filter(|entry| {
                    &entry.session_id == session_id
                        && type_.is_none_or(|type_| {
                            serde_json::to_value(&entry.type_).ok() == Some(json!(type_))
                        })
                })
                .cloned()
                .collect())
        }
        fn create_session(&self, input: &CreateSessionInput) -> Result<SessionInfo, PortError> {
            let now = now_ms();
            let mut value = serde_json::to_value(input)
                .map_err(|error| PortError::failed(error.to_string()))?;
            let created = input.time.as_ref().and_then(|time| time.created);
            let updated = input.time.as_ref().and_then(|time| time.updated);
            value["taskType"] = json!(input.task_type.unwrap_or(SessionTaskType::Interactive));
            value["time"] = json!({
                "created": created.unwrap_or(now),
                "updated": updated.or(created).unwrap_or(now),
            });
            let session: SessionInfo = serde_json::from_value(value)
                .map_err(|error| PortError::failed(error.to_string()))?;
            let mut sessions = locked(&self.sessions);
            sessions.retain(|existing| existing.id != session.id);
            sessions.push(session.clone());
            Ok(session)
        }
        fn update_session(&self, input: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
            let mut sessions = locked(&self.sessions);
            let Some(session) = sessions.iter_mut().find(|session| session.id == input.id) else {
                return Err(PortError::failed(format!("Unknown session: {}", input.id)));
            };
            if let Some(title) = &input.title {
                session.title = title.clone();
            }
            if let Some(title_source) = input.title_source {
                session.title_source = Some(title_source);
            }
            if let Maybe::Value(title_message_id) = &input.title_message_id {
                session.title_message_id = Some(title_message_id.clone());
            }
            session.time.updated = now_ms();
            Ok(session.clone())
        }
        fn get_session(&self, session_id: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            Ok(locked(&self.sessions)
                .iter()
                .find(|session| &session.id == session_id)
                .cloned())
        }
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
            Ok(locked(&self.sessions).clone())
        }
        fn save_message(&self, input: &MessageInfo, _: Option<&CopyFrom>) -> Result<(), PortError> {
            locked(&self.messages_by_session).push(input.clone());
            Ok(())
        }
        fn remove_message(
            &self,
            session_id: &SessionId,
            message_id: &MessageId,
        ) -> Result<(), PortError> {
            locked(&self.messages_by_session).retain(|message| {
                !(message.session_id() == session_id && message.id() == message_id)
            });
            locked(&self.parts_by_message)
                .retain(|part| part_key(part, "messageID") != message_id.as_str());
            Ok(())
        }
        fn save_part(&self, input: &MessagePart, _: Option<&CopyFrom>) -> Result<(), PortError> {
            locked(&self.parts_by_message).push(input.clone());
            Ok(())
        }
        fn remove_part(
            &self,
            _: &SessionId,
            message_id: &MessageId,
            part_id: &PartId,
        ) -> Result<(), PortError> {
            locked(&self.parts_by_message).retain(|part| {
                !(part_key(part, "messageID") == message_id.as_str()
                    && part_key(part, "id") == part_id.as_str())
            });
            Ok(())
        }
        fn message_with_parts(
            &self,
            _: &SessionId,
            _: &MessageId,
        ) -> Result<Option<MessageWithParts>, PortError> {
            unused("messageWithParts")
        }
        fn messages(&self, session_id: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            let parts = locked(&self.parts_by_message).clone();
            Ok(locked(&self.messages_by_session)
                .iter()
                .filter(|message| message.session_id() == session_id)
                .map(|message| MessageWithParts {
                    info: message.clone(),
                    parts: parts
                        .iter()
                        .filter(|part| part_key(part, "messageID") == message.id().as_str())
                        .cloned()
                        .collect(),
                })
                .collect())
        }
        fn read_todos(&self, session_id: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            Ok(locked(&self.todos_by_session)
                .iter()
                .find(|(id, _)| id == session_id)
                .map(|(_, todos)| todos.clone())
                .unwrap_or_default())
        }
        fn update_todos(
            &self,
            session_id: &SessionId,
            todos: &[TodoItem],
        ) -> Result<(), PortError> {
            let mut todos_by_session = locked(&self.todos_by_session);
            todos_by_session.retain(|(id, _)| id != session_id);
            todos_by_session.push((session_id.clone(), todos.to_vec()));
            Ok(())
        }
        fn read_target(&self, _: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            unused("readTarget")
        }
        fn set_target(&self, _: &SetTargetInput) -> Result<SessionGoal, PortError> {
            unused("setTarget")
        }
        fn create_target(&self, _: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
            unused("createTarget")
        }
        fn update_target_status(
            &self,
            _: &SessionId,
            _: GoalStatus,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused("updateTargetStatus")
        }
        fn account_target_usage(
            &self,
            _: &AccountTargetUsageInput,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused("accountTargetUsage")
        }
        fn update_target_summary_title(
            &self,
            _: &SessionId,
            _: &str,
            _: &str,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused("updateTargetSummaryTitle")
        }
        fn clear_target(&self, _: &SessionId) -> Result<bool, PortError> {
            unused("clearTarget")
        }
        fn get_project_permission(
            &self,
            project_id: &ProjectId,
        ) -> Result<Option<PermissionRuleset>, PortError> {
            Ok(locked(&self.permissions_by_project)
                .iter()
                .find(|(id, _)| id == project_id)
                .map(|(_, permission)| permission.clone()))
        }
        fn save_project_permission(
            &self,
            project_id: &ProjectId,
            permission: &PermissionRuleset,
        ) -> Result<PermissionRuleset, PortError> {
            let mut permissions = locked(&self.permissions_by_project);
            permissions.retain(|(id, _)| id != project_id);
            permissions.push((project_id.clone(), permission.clone()));
            Ok(permission.clone())
        }
        fn set_revert(
            &self,
            _: &SessionId,
            _: &SessionRevert,
            _: Option<&RevertSummary>,
        ) -> Result<(), PortError> {
            unused("setRevert")
        }
        fn clear_revert(&self, _: &SessionId) -> Result<(), PortError> {
            unused("clearRevert")
        }
        fn as_usage_store(&self) -> Option<&dyn UsageStorePort> {
            locked(&self.tool_usage_records)
                .is_some()
                .then_some(self as &dyn UsageStorePort)
        }
    }

    /// The usage half of a store made with `new_usage_port` (the original's duck test sees
    /// `recordModelUsage`, `upsertTurnUsage`, `upsertToolUsage` and `pruneUsage`); only tool
    /// records are kept, the rest answer as a store that records nothing.
    impl UsageStorePort for RecordingSessionStore {
        fn record_model_usage(&self, _: &ModelUsageRecord) -> Result<(), PortError> {
            Ok(())
        }
        fn upsert_turn_usage(&self, _: &TurnUsageRecord) -> Result<(), PortError> {
            Ok(())
        }
        fn upsert_tool_usage(&self, input: &ToolUsageRecord) -> Result<(), PortError> {
            if let Some(records) = locked(&self.tool_usage_records).as_mut() {
                records.push(input.clone());
            }
            Ok(())
        }
        fn prune_usage(&self, _: Option<i64>) -> Result<(), PortError> {
            Ok(())
        }
        fn query_app_usage(
            &self,
            _: &AppUsageQueryInput,
        ) -> Result<AppUsageQueryResult, PortError> {
            unused("queryAppUsage")
        }
        fn query_task_usage(
            &self,
            _: &TaskUsageQueryInput,
        ) -> Result<TaskUsageQueryResult, PortError> {
            unused("queryTaskUsage")
        }
    }

    // The fake's behaviour against the original store's, rows `store.*` of
    // lanes/t5/runtime_tests_probe.ts.
    #[test]
    fn the_fake_answers_as_the_original_store() {
        let (_, store) = RecordingSessionStore::new_port();
        let session_id = zc_contracts::interfaces::shared::create_session_id(Some(
            "00000000-0000-4000-8000-000000000001",
        ));
        assert_eq!(store.read_todos(&session_id).expect("reads"), []);
        let todos: Vec<TodoItem> = serde_json::from_value(
            json!([{ "content": "a", "status": "pending", "priority": "medium" }]),
        )
        .expect("a todo parses");
        store.update_todos(&session_id, &todos).expect("updates");
        assert_eq!(
            zc_json::stringify::to_string(&json!(store.read_todos(&session_id).expect("reads"))),
            r#"[{"content":"a","status":"pending","priority":"medium"}]"#
        );

        let input: CreateSessionInput = serde_json::from_value(json!({
            "id": session_id, "projectID": "p", "slug": "s", "directory": "/work/probe",
            "title": "t", "version": "1", "time": { "created": 5 },
        }))
        .expect("a create input parses");
        let created = store.create_session(&input).expect("creates");
        assert_eq!(created.task_type, SessionTaskType::Interactive);
        assert_eq!((created.time.created, created.time.updated), (5, 5));
        let update: UpdateSessionInput =
            serde_json::from_value(json!({ "id": session_id, "title": "u" }))
                .expect("an update input parses");
        let updated = store.update_session(&update).expect("updates");
        assert_eq!(updated.title, "u");
        assert_eq!(updated.time.created, 5);
        assert!(updated.time.updated > 5);

        let other = zc_contracts::interfaces::shared::create_session_id(Some(
            "00000000-0000-4000-8000-000000000002",
        ));
        assert_eq!(store.get_session(&other).expect("reads"), None);
        let unknown: UpdateSessionInput =
            serde_json::from_value(json!({ "id": other, "title": "x" }))
                .expect("an update input parses");
        let error = store.update_session(&unknown).expect_err("unknown");
        assert!(error.to_string().contains("Unknown session: "));
    }
}
