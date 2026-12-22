//! Port of `apps/zcode-cli/packages/core/src/tool/executor/impl.ts` (191 lines): the tool
//! executor (`ToolExecutorImpl`) over its dependencies and `createToolExecutor`.
//!
//! Differences:
//! - The class methods are inherent methods of [`ToolExecutorImpl`]; the `impl ToolExecutor`
//!   block is one line per method that calls them (the shape of the runtime's method traits).
//! - [`create_tool_executor`] returns `Arc<ToolExecutorImpl>` (the original's `ToolExecutor`
//!   interface value): it coerces to `Arc<dyn ToolExecutor>` at the call site.
//! - The original hands its own `ToolExecutorDeps` to `new BackgroundTaskTracker(deps)`; the
//!   port's tracker takes [`BackgroundTaskTrackerDeps`] (lane t2/t3's file), built here by
//!   [`background_task_tracker_deps`]: the event sink drops the sink's error (the tracker's
//!   emitter returns nothing), a queued notification is the executor's command with `Some` task
//!   and tool, the policy input carries the scope as `Some`, the clock is the system clock, and
//!   no direct waiter is given (the contracts `ExecutionPort` has no `waitForBackgroundTask`;
//!   the tracker polls).
//! - `executeSchedule`'s async generator is the boxed [`ToolScheduleRun`] the trait declares.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use zc_contracts::hooks::index::HookPermissionDecision;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::shared::TurnId;
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, TraceContext, create_root_trace_context,
};
use zc_rt::{CancelToken, SystemClock};

use crate::permission::broker::create_deny_permission_broker;
use crate::runtime::types::RuntimeError;
use crate::tool::executor::background_tasks::{
    BackgroundTaskNotificationPolicyInput as TrackerPolicyInput, BackgroundTaskTracker,
    BackgroundTaskTrackerDeps,
};
use crate::tool::executor::batch_runner::{execute_tool_batch, execute_tool_schedule};
use crate::tool::executor::call_runner::execute_tool_call;
use crate::tool::executor::hook_flow::run_pre_tool_use_hooks;
use crate::tool::executor::permission_flow::{ResolveToolPermissionInput, resolve_tool_permission};
use crate::tool::executor::permission_response::on_executor::PermissionFlowResult;
use crate::tool::executor::types::{
    BackgroundTaskNotificationCommand, BackgroundTaskNotificationPolicyInput,
    ToolBatchExecuteOptions, ToolExecuteOptions, ToolExecutor, ToolExecutorDeps,
    ToolExecutorOptions, ToolScheduleRun,
};
use crate::tool::executor::validation::validate_input;
use crate::tool::scheduler::ToolSchedule;
use crate::tool::types::{
    ExecutableToolCall, ReadFileStateMap, ToolEntry, ToolExecutionResult, ToolRuntimeScope,
};

/// `ToolExecutorImpl`.
#[derive(Clone)]
pub struct ToolExecutorImpl {
    deps: ToolExecutorDeps,
    background_tasks: Arc<BackgroundTaskTracker>,
}

impl ToolExecutorImpl {
    /// `new ToolExecutorImpl(options)`.
    pub fn new(options: ToolExecutorOptions) -> ToolExecutorImpl {
        let get_working_directory = match options.get_working_directory.clone() {
            Some(get) => get,
            None => {
                let working_directory = options.working_directory.clone();
                Arc::new(move || working_directory.clone().unwrap_or_else(|| ".".to_string()))
            }
        };
        let get_workspace_root = match options.get_workspace_root.clone() {
            Some(get) => get,
            None => {
                let workspace_root = options.workspace_root.clone();
                let get_working_directory = options.get_working_directory.clone();
                let working_directory = options.working_directory.clone();
                Arc::new(move || {
                    workspace_root
                        .clone()
                        .or_else(|| get_working_directory.as_ref().map(|get| get()))
                        .or_else(|| working_directory.clone())
                        .unwrap_or_else(|| ".".to_string())
                })
            }
        };
        let get_mode = match options.get_mode.clone() {
            Some(get) => get,
            None => {
                let mode = options.mode;
                Arc::new(move || mode.unwrap_or(CollaborationMode::Build))
            }
        };
        let deps = ToolExecutorDeps {
            agent_telemetry: options.agent_telemetry,
            agent_telemetry_actor_kind: options.agent_telemetry_actor_kind,
            registry: options.registry,
            permission_service: options.permission_service,
            permission_broker: options
                .permission_broker
                .unwrap_or_else(create_deny_permission_broker),
            emit_event: options.emit_event,
            enqueue_background_task_notification: options.enqueue_background_task_notification,
            should_enqueue_background_task_notification: options
                .should_enqueue_background_task_notification,
            session_id: options.session_id,
            turn_id: options.turn_id,
            default_timeout_ms: options.default_timeout_ms.unwrap_or(300_000),
            permission_timeout_ms: options.permission_timeout_ms,
            logger: options.logger,
            background_task_control_port: options.background_task_control_port,
            execution_port: options.execution_port,
            bash_background_lifecycle: options.bash_background_lifecycle,
            browser_control_port: options.browser_control_port,
            browser_documentation_root: options.browser_documentation_root,
            file_system_port: options.file_system_port,
            http_client_port: options.http_client_port,
            image_processor_port: options.image_processor_port,
            pdf_document_port: options.pdf_document_port,
            model: options.model,
            embedded_search_backend: options.embedded_search_backend,
            native_search_enhancements_enabled: options.native_search_enhancements_enabled,
            embedded_search_branch_enabled: options.embedded_search_branch_enabled,
            skill_port: options.skill_port,
            subagent_port: options.subagent_port,
            coordinator_response_port: options.coordinator_response_port,
            workflow_submit_port: options.workflow_submit_port,
            workflow_escalate_port: options.workflow_escalate_port,
            artifact_store: options.artifact_store,
            automation_port: options.automation_port,
            off_peak_port: options.off_peak_port,
            topic_resource_port: options.topic_resource_port,
            session_store: options.session_store,
            session_mode_port: options.session_mode_port,
            workflow_port: options.workflow_port,
            dynamic_workflow_run_port: options.dynamic_workflow_run_port,
            dynamic_workflow_snippet_port: options.dynamic_workflow_snippet_port,
            model_catalog_port: options.model_catalog_port,
            runtime_task_registry: options.runtime_task_registry,
            read_file_state: options
                .read_file_state
                .unwrap_or_else(|| Arc::new(Mutex::new(ReadFileStateMap::new()))),
            has_loaded_skill: options.has_loaded_skill,
            subagent_background_bash_max_ms: options.subagent_background_bash_max_ms,
            bash_shell_selection: options.bash_shell_selection,
            get_bash_shell_selection: options.get_bash_shell_selection,
            get_working_directory,
            set_working_directory: options.set_working_directory,
            get_workspace_root,
            workspace_identity: options.workspace_identity,
            remote_session_id: options.remote_session_id,
            client_mode: options.client_mode,
            delivery_kind: options.delivery_kind,
            get_memory_root: options.get_memory_root,
            runtime_scope: options.runtime_scope.unwrap_or(ToolRuntimeScope::Main),
            trace_context: options.trace_context,
            get_mode,
            max_concurrency: options.max_concurrency.unwrap_or(10),
            hook_runner: options.hook_runner,
        };
        let background_tasks = Arc::new(BackgroundTaskTracker::new(background_task_tracker_deps(
            &deps,
        )));
        ToolExecutorImpl {
            deps,
            background_tasks,
        }
    }

    /// The executor's dependencies (the original's private `deps`, read by its tests).
    pub fn deps(&self) -> &ToolExecutorDeps {
        &self.deps
    }

    /// `authorizeAppTool(toolCall, entry, options?)`.
    pub fn authorize_app_tool(
        &self,
        tool_call: &ExecutableToolCall,
        entry: &ToolEntry,
        options: Option<&ToolExecuteOptions>,
    ) -> Result<Value, RuntimeError> {
        let never = CancelToken::new();
        let signal = options
            .and_then(|options| options.signal.as_ref())
            .unwrap_or(&never);
        signal.check()?;
        let trace = options
            .and_then(|options| options.trace_context.clone())
            .or_else(|| self.deps.trace_context.clone())
            .unwrap_or_else(|| {
                create_root_trace_context(CreateRootTraceContextOptions {
                    session_id: Some(self.deps.session_id.clone()),
                    ..Default::default()
                })
            });
        let mode = (self.deps.get_mode)();
        if let Some(invalid) = validate_input(&tool_call.input, entry) {
            return Err(RuntimeError::new(invalid.message));
        }
        let hooks = run_pre_tool_use_hooks(
            &self.deps,
            tool_call,
            &tool_call.input,
            entry,
            mode,
            &trace,
            signal,
        )?;
        if hooks.prevent_continuation == Some(true)
            || hooks.permission_behavior == Some(HookPermissionDecision::Deny)
        {
            return Err(RuntimeError::new(
                hooks
                    .stop_reason
                    .clone()
                    .unwrap_or_else(|| "Tool denied by host hook".to_string()),
            ));
        }
        let input = hooks
            .updated_input
            .clone()
            .unwrap_or_else(|| tool_call.input.clone());
        if let Some(updated_invalid) = validate_input(&input, entry) {
            return Err(RuntimeError::new(updated_invalid.message));
        }
        let decision = resolve_tool_permission(ResolveToolPermissionInput {
            deps: &self.deps,
            tool_call,
            entry,
            execution_input: input,
            pre_tool_hook_result: &hooks,
            mode,
            trace_context: &trace,
            signal: Some(signal),
            telemetry: None,
            prepared_context: None,
        });
        signal.check()?;
        match decision {
            PermissionFlowResult::Allowed {
                execution_input, ..
            } => Ok(execution_input),
            PermissionFlowResult::Denied(result) => Err(RuntimeError::new(
                result
                    .error
                    .as_ref()
                    .map(|error| error.message.clone())
                    .unwrap_or_else(|| "Tool denied by host policy".to_string()),
            )),
        }
    }

    /// `execute(toolCall, options?)`.
    pub fn execute(
        &self,
        tool_call: &ExecutableToolCall,
        options: Option<&ToolExecuteOptions>,
    ) -> Result<ToolExecutionResult, RuntimeError> {
        execute_tool_call(&self.deps, &self.background_tasks, tool_call, options)
    }

    /// `trackExternalBackgroundTask(toolCall, output, traceContext, turnId?)`.
    pub fn track_external_background_task(
        &self,
        tool_call: &ExecutableToolCall,
        output: &Map<String, Value>,
        trace_context: &TraceContext,
        turn_id: Option<&str>,
    ) -> Result<(), RuntimeError> {
        // The same tracker instance and the same trackBackgroundTask as the submit path: the
        // resume re-arm behaves by construction like the tool's launch path, the two cannot
        // drift (see the ToolExecutor interface comment).
        self.background_tasks.track_background_task(
            tool_call,
            &Value::Object(output.clone()),
            trace_context,
            turn_id,
        );
        Ok(())
    }

    /// `executeBatch(toolCalls, options?)`.
    pub fn execute_batch(
        &self,
        tool_calls: &[ExecutableToolCall],
        options: Option<&ToolBatchExecuteOptions>,
    ) -> Result<Vec<ToolExecutionResult>, RuntimeError> {
        execute_tool_batch(
            &self.deps,
            &|tool_call: &ExecutableToolCall, execute_options: Option<&ToolExecuteOptions>| {
                self.execute(tool_call, execute_options)
            },
            tool_calls,
            options,
        )
    }

    /// `executeSchedule(toolCalls, schedule, options?)`.
    pub fn execute_schedule(
        &self,
        tool_calls: Vec<ExecutableToolCall>,
        schedule: ToolSchedule,
        options: Option<ToolBatchExecuteOptions>,
    ) -> Box<dyn ToolScheduleRun> {
        let executor = self.clone();
        execute_tool_schedule(
            self.deps.clone(),
            Arc::new(
                move |batch_tool_calls: &[ExecutableToolCall],
                      batch_options: Option<&ToolBatchExecuteOptions>| {
                    executor.execute_batch(batch_tool_calls, batch_options)
                },
            ),
            tool_calls,
            schedule,
            options,
        )
    }
}

impl ToolExecutor for ToolExecutorImpl {
    fn authorize_app_tool(
        &self,
        tool_call: &ExecutableToolCall,
        entry: &ToolEntry,
        options: Option<&ToolExecuteOptions>,
    ) -> Option<Result<Value, RuntimeError>> {
        Some(ToolExecutorImpl::authorize_app_tool(
            self, tool_call, entry, options,
        ))
    }

    fn execute(
        &self,
        tool_call: &ExecutableToolCall,
        options: Option<&ToolExecuteOptions>,
    ) -> Result<ToolExecutionResult, RuntimeError> {
        ToolExecutorImpl::execute(self, tool_call, options)
    }

    fn execute_batch(
        &self,
        tool_calls: &[ExecutableToolCall],
        options: Option<&ToolBatchExecuteOptions>,
    ) -> Result<Vec<ToolExecutionResult>, RuntimeError> {
        ToolExecutorImpl::execute_batch(self, tool_calls, options)
    }

    fn execute_schedule(
        &self,
        tool_calls: Vec<ExecutableToolCall>,
        schedule: ToolSchedule,
        options: Option<ToolBatchExecuteOptions>,
    ) -> Box<dyn ToolScheduleRun> {
        ToolExecutorImpl::execute_schedule(self, tool_calls, schedule, options)
    }

    fn track_external_background_task(
        &self,
        tool_call: &ExecutableToolCall,
        output: &Map<String, Value>,
        trace_context: &TraceContext,
        turn_id: Option<&TurnId>,
    ) -> Result<(), RuntimeError> {
        ToolExecutorImpl::track_external_background_task(
            self,
            tool_call,
            output,
            trace_context,
            turn_id.map(String::as_str),
        )
    }
}

/// `createToolExecutor(options)`.
pub fn create_tool_executor(options: ToolExecutorOptions) -> Arc<ToolExecutorImpl> {
    Arc::new(ToolExecutorImpl::new(options))
}

/// The tracker's view of the executor's deps (the original passes the deps themselves).
fn background_task_tracker_deps(deps: &ToolExecutorDeps) -> BackgroundTaskTrackerDeps {
    let emit_event = deps.emit_event.clone();
    let enqueue = deps.enqueue_background_task_notification.clone();
    let should_enqueue = deps.should_enqueue_background_task_notification.clone();
    let runtime_scope = deps.runtime_scope;
    BackgroundTaskTrackerDeps {
        session_id: deps.session_id.clone(),
        runtime_task_registry: deps.runtime_task_registry.clone(),
        execution_port: deps.execution_port.clone(),
        background_task_waiter: None,
        emit_event: Arc::new(move |event| {
            // The original awaits the sink inside a try whose catch only logs.
            let _ = emit_event(event);
        }),
        enqueue_background_task_notification: enqueue.map(|enqueue| {
            Arc::new(move |request: crate::tool::executor::background_tasks::BackgroundTaskNotificationRequest| {
                enqueue(BackgroundTaskNotificationCommand {
                    origin_meta: request.origin_meta,
                    task_id: Some(request.task_id),
                    text: request.text,
                    tool_name: Some(request.tool_name),
                    trace_context: request.trace_context,
                });
                Ok(())
            }) as _
        }),
        should_enqueue_background_task_notification: should_enqueue.map(|should_enqueue| {
            Arc::new(move |input: &TrackerPolicyInput| {
                should_enqueue(&BackgroundTaskNotificationPolicyInput {
                    runtime_scope: input.runtime_scope.unwrap_or(runtime_scope),
                    status: input.status.clone(),
                    task_id: input.task_id.clone(),
                    tool_name: input.tool_name.clone(),
                    trace_context: input.trace_context.clone(),
                })
            }) as _
        }),
        runtime_scope: Some(runtime_scope),
        clock: Arc::new(SystemClock::new()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::permission::service::PermissionService;
    use crate::tool::executor::types::{GetMode, GetString};

    fn options() -> ToolExecutorOptions {
        let deps = crate::tool::executor::permission_rules_persistence::tests::bare_deps();
        ToolExecutorOptions {
            agent_telemetry: None,
            agent_telemetry_actor_kind: None,
            registry: deps.registry,
            permission_service: Arc::new(PermissionService::default()),
            permission_broker: None,
            emit_event: deps.emit_event,
            enqueue_background_task_notification: None,
            should_enqueue_background_task_notification: None,
            session_id: "s".to_string(),
            turn_id: None,
            default_timeout_ms: None,
            permission_timeout_ms: None,
            logger: None,
            background_task_control_port: None,
            execution_port: None,
            bash_background_lifecycle: None,
            browser_control_port: None,
            browser_documentation_root: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            model: None,
            embedded_search_backend: None,
            native_search_enhancements_enabled: None,
            embedded_search_branch_enabled: None,
            skill_port: None,
            subagent_port: None,
            coordinator_response_port: None,
            workflow_submit_port: None,
            workflow_escalate_port: None,
            artifact_store: None,
            automation_port: None,
            off_peak_port: None,
            topic_resource_port: None,
            session_store: None,
            session_mode_port: None,
            workflow_port: None,
            dynamic_workflow_run_port: None,
            dynamic_workflow_snippet_port: None,
            model_catalog_port: None,
            runtime_task_registry: None,
            read_file_state: None,
            has_loaded_skill: None,
            subagent_background_bash_max_ms: None,
            bash_shell_selection: None,
            get_bash_shell_selection: None,
            working_directory: None,
            workspace_root: None,
            workspace_identity: None,
            remote_session_id: None,
            client_mode: None,
            delivery_kind: None,
            runtime_scope: None,
            get_working_directory: None,
            set_working_directory: None,
            get_workspace_root: None,
            get_memory_root: None,
            trace_context: None,
            mode: None,
            get_mode: None,
            max_concurrency: None,
            hook_runner: None,
        }
    }

    fn printed(options: ToolExecutorOptions) -> String {
        let executor = create_tool_executor(options);
        let deps = executor.deps();
        let read_file_state = deps
            .read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len();
        json!({
            "defaultTimeoutMs": deps.default_timeout_ms,
            "cwd": (deps.get_working_directory)(),
            "root": (deps.get_workspace_root)(),
            "runtimeScope": deps.runtime_scope,
            "mode": (deps.get_mode)(),
            "maxConcurrency": deps.max_concurrency,
            "readFileState": read_file_state,
        })
        .to_string()
    }

    // Every expected value was printed by the original (lanes/t7/impl_probe.ts; its broker
    // column is the deny broker's answer, not compared here).
    #[test]
    fn create_tool_executor_fills_the_original_defaults() {
        let get_cwd: GetString = Arc::new(|| "/g".to_string());
        let get_mode: GetMode = Arc::new(|| CollaborationMode::Build);
        let cases: Vec<(&str, ToolExecutorOptions, &str)> = vec![
            (
                "bare",
                options(),
                r#"{"defaultTimeoutMs":300000,"cwd":".","root":".","runtimeScope":"main","mode":"build","maxConcurrency":10,"readFileState":0}"#,
            ),
            (
                "cwd",
                ToolExecutorOptions {
                    working_directory: Some("/w".to_string()),
                    ..options()
                },
                r#"{"defaultTimeoutMs":300000,"cwd":"/w","root":"/w","runtimeScope":"main","mode":"build","maxConcurrency":10,"readFileState":0}"#,
            ),
            (
                "cwd+root",
                ToolExecutorOptions {
                    working_directory: Some("/w".to_string()),
                    workspace_root: Some("/r".to_string()),
                    ..options()
                },
                r#"{"defaultTimeoutMs":300000,"cwd":"/w","root":"/r","runtimeScope":"main","mode":"build","maxConcurrency":10,"readFileState":0}"#,
            ),
            (
                "getcwd",
                ToolExecutorOptions {
                    working_directory: Some("/w".to_string()),
                    get_working_directory: Some(get_cwd),
                    ..options()
                },
                r#"{"defaultTimeoutMs":300000,"cwd":"/g","root":"/g","runtimeScope":"main","mode":"build","maxConcurrency":10,"readFileState":0}"#,
            ),
            (
                "set",
                ToolExecutorOptions {
                    default_timeout_ms: Some(5),
                    runtime_scope: Some(ToolRuntimeScope::Subagent),
                    mode: Some(CollaborationMode::Plan),
                    max_concurrency: Some(3),
                    ..options()
                },
                r#"{"defaultTimeoutMs":5,"cwd":".","root":".","runtimeScope":"subagent","mode":"plan","maxConcurrency":3,"readFileState":0}"#,
            ),
            (
                "getmode",
                ToolExecutorOptions {
                    mode: Some(CollaborationMode::Plan),
                    get_mode: Some(get_mode),
                    ..options()
                },
                r#"{"defaultTimeoutMs":300000,"cwd":".","root":".","runtimeScope":"main","mode":"build","maxConcurrency":10,"readFileState":0}"#,
            ),
        ];
        for (label, options, expected) in cases {
            assert_eq!(printed(options), expected, "{label}");
        }
    }

    /// The Echo tool of lanes/t7/execute_e2e_probe.ts: read-only, no approval, returns
    /// `{ echo: input.text }`.
    fn echo_entry() -> ToolEntry {
        use zc_contracts::interfaces::session_port::RiskLevel;
        use zc_contracts::tools::contract::ToolSideEffectScope;
        let mut entry = crate::tool::handlers::deferred_tool_call::deferred_tool_call_entry();
        entry.declaration.capability = "Echo the text".to_string();
        entry.declaration.input_schema = json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false})
            .as_object()
            .cloned()
            .unwrap_or_default();
        entry.runtime_input_schema = None;
        let permission = &mut entry.declaration.permission;
        permission.permission = "echo".to_string();
        permission.reason = "Echo".to_string();
        permission.risk_level = RiskLevel::Low;
        permission.side_effect_scope = ToolSideEffectScope::None;
        permission.needs_approval = false;
        let metadata = &mut entry.metadata;
        metadata.name = "Echo".to_string();
        metadata.description = Some("Echo".to_string());
        metadata.read_only = true;
        metadata.concurrent_safe = true;
        metadata.side_effect_scope = ToolSideEffectScope::None;
        metadata.risk_level = RiskLevel::Low;
        metadata.needs_approval = false;
        entry.handler = Arc::new(|input: &Value, _context| {
            Ok(json!({ "echo": input.get("text").cloned().unwrap_or(Value::Null) }))
        });
        entry
    }

    /// lanes/t7/execute_e2e_probe.ts: one call through `create_tool_executor(..)` as
    /// `Arc<dyn ToolExecutor>`: ToolCallStarted then ToolCallResult, the result; then a registry
    /// miss: one ToolCallError and the not-found result.
    #[test]
    fn one_call_runs_end_to_end_through_the_trait() {
        use crate::tool::registry::{ToolRegistryRegisterOptions, create_tool_registry};
        let registry = create_tool_registry();
        registry.register(
            echo_entry(),
            ToolRegistryRegisterOptions {
                silent_duplicate_warning: Some(true),
            },
        );
        let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let mut options = options();
        options.registry = registry;
        options.session_id = "s".to_string();
        options.turn_id = Some("t".to_string());
        options.working_directory = Some("/w".to_string());
        options.mode = Some(CollaborationMode::Build);
        options.emit_event = Arc::new(move |event| {
            let mut payload = event.payload.as_object().cloned().unwrap_or_default();
            payload.remove("startedAt");
            if payload.contains_key("duration") {
                payload.insert("duration".to_string(), json!("masked"));
            }
            if let Some(perf) = payload
                .get_mut("result")
                .and_then(|result| result.get_mut("perf"))
                .and_then(Value::as_object_mut)
            {
                perf.insert("totalMs".to_string(), json!("masked"));
            }
            sink.lock().unwrap().push(json!({
                "type": event.type_,
                "turnId": event.turn_id,
                "payload": payload,
            }));
            Ok(())
        });
        let executor: Arc<dyn ToolExecutor> = create_tool_executor(options);

        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "Echo".to_string(),
            input: json!({"text": "hi"}),
        };
        let result = executor.execute(&call, None).unwrap();
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                json!({"type":"tool_call_started","turnId":"t","payload":{"toolCallId":"c1","toolName":"Echo","readOnly":true,"sideEffectScope":"none"}}),
                json!({"type":"tool_call_result","turnId":"t","payload":{"toolCallId":"c1","result":{"success":true,"content":"{\"echo\":\"hi\"}","perf":{"totalMs":"masked","permissionWaitMs":0},"truncated":false,"originalBytes":13,"returnedBytes":13,"budgetStrategy":"truncate"},"duration":"masked"}}),
            ]
        );
        assert!(result.success);
        assert_eq!(result.output, json!({"echo": "hi"}));
        assert_eq!(
            serde_json::to_value(&result.model_content).unwrap(),
            json!("{\"echo\":\"hi\"}")
        );
        assert_eq!(
            serde_json::to_value(&result.serialization).unwrap(),
            json!({"content":"{\"echo\":\"hi\"}","modelContent":"{\"echo\":\"hi\"}","originalBytes":13,"returnedBytes":13,"truncated":false,"budgetStrategy":"truncate"})
        );
        let performance = result.performance.expect("performance");
        assert_eq!(performance.permission_wait_ms, Some(0));
        assert!(performance.total_ms.is_some());

        events.lock().unwrap().clear();
        let missing = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c2".to_string(),
            name: "Nope".to_string(),
            input: json!({}),
        };
        let result = executor.execute(&missing, None).unwrap();
        assert!(!result.success);
        let error = result.error.expect("error");
        assert_eq!(
            (
                error.type_.as_str(),
                error.message.as_str(),
                error.code.as_deref()
            ),
            (
                "tool_not_found",
                "Tool not found: Nope",
                Some("TOOL_NOT_FOUND")
            )
        );
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], json!("tool_call_error"));
        assert_eq!(events[0]["turnId"], json!("t"));
        assert_eq!(events[0]["payload"]["toolCallId"], json!("c2"));
        assert_eq!(
            events[0]["payload"]["error"]["type"],
            json!("tool_not_found")
        );
        assert_eq!(
            events[0]["payload"]["error"]["message"],
            json!("Tool not found: Nope")
        );
    }

    /// An executor over `entry` whose session events are counted.
    fn counting_executor(
        entry: ToolEntry,
        configure: impl FnOnce(&mut ToolExecutorOptions),
    ) -> (Arc<dyn ToolExecutor>, Arc<Mutex<Vec<String>>>) {
        use crate::tool::registry::{ToolRegistryRegisterOptions, create_tool_registry};
        let registry = create_tool_registry();
        registry.register(
            entry,
            ToolRegistryRegisterOptions {
                silent_duplicate_warning: Some(true),
            },
        );
        let events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let mut options = options();
        options.registry = registry;
        options.session_id = "s".to_string();
        options.turn_id = Some("t".to_string());
        options.working_directory = Some("work".to_string());
        options.mode = Some(CollaborationMode::Build);
        options.emit_event = Arc::new(move |event| {
            sink.lock().unwrap().push(event.type_.as_str().to_string());
            Ok(())
        });
        configure(&mut options);
        (create_tool_executor(options), events)
    }

    /// lanes/t7/fill_resolve_execute_probe.ts: FillWorkflowHole whose run port's getTask throws
    /// `new Error("port down")` while resolveInput runs: the original's execute rejects with
    /// `{"isError":true,"name":"Error","message":"port down"}` and emits no event (`[]`).
    #[test]
    fn a_rejected_input_resolution_rejects_execute() {
        use crate::tool::handlers::fill_workflow_hole::fill_workflow_hole_tool_entry;
        use crate::tool::handlers::list_workflow_runs::test_port::ScriptedPort;
        let entry = fill_workflow_hole_tool_entry();
        let name = entry.metadata.name.clone();
        let (executor, events) = counting_executor(entry, |options| {
            options.dynamic_workflow_run_port = Some(Arc::new(ScriptedPort {
                throws: Some("port down".to_string()),
                ..Default::default()
            }));
        });
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name,
            input: json!({ "run_id": "r1", "hole_id": "h1", "script": "return 1;" }),
        };
        let Err(error) = executor.execute(&call, None) else {
            panic!("execute rejects");
        };
        assert_eq!(error.name(), "Error");
        assert_eq!(error.message(), "port down");
        assert!(events.lock().unwrap().is_empty());
    }

    /// lanes/t7/port_error_probe.ts, line `executor`: a WorkflowSubmitPort whose respond throws
    /// `new Error("port down")` gives `success:false` and the error
    /// `{"type":"Error","message":"port down","stack":...}`. A JavaScript stack cannot exist in
    /// Rust: the key is left out, the other keys are equal.
    #[test]
    fn a_foreign_thrown_port_error_keeps_its_name() {
        use zc_contracts::interfaces::session_port::PortError;
        use zc_contracts::interfaces::workflow_submit_port::{
            SubmitResultRequest, SubmitVerdict, WorkflowSubmitPort,
        };

        use crate::tool::handlers::submit_result::submit_result_tool_entry;

        struct DownPort;
        impl WorkflowSubmitPort for DownPort {
            fn respond(&self, _request: SubmitResultRequest) -> Result<SubmitVerdict, PortError> {
                Err(PortError::failed("port down"))
            }
        }
        let (executor, _events) = counting_executor(submit_result_tool_entry(), |options| {
            options.workflow_submit_port = Some(Arc::new(DownPort));
        });
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "submit_result".to_string(),
            input: json!({ "result": 1 }),
        };
        let result = executor.execute(&call, None).unwrap();
        assert!(!result.success);
        assert_eq!(
            serde_json::to_string(&result.error).unwrap(),
            r#"{"type":"Error","message":"port down"}"#
        );
    }

    /// A file system whose two searches replay what the original's NodeFileSystemAdapter
    /// returned over lanes/t5/scratch/es_project (lanes/t5/embedded_search_off_probe.ts, rows
    /// `OFF SEARCH_FILES` and `OFF SEARCH_TEXT`, the scratch root written as "/project").
    struct ReplayedSearches;

    macro_rules! replay_unused {
        ($name:ident, $request:ty, $result:ty) => {
            fn $name(
                &self,
                _request: &$request,
                _options: &zc_contracts::interfaces::file_system_port::FileSystemOperationOptions,
                _cancel: &zc_rt::CancelToken,
            ) -> Result<$result, zc_contracts::interfaces::file_system_port::FileSystemPortError> {
                use zc_contracts::interfaces::file_system_port::{
                    FileSystemErrorCode, FileSystemErrorDetails, create_file_system_error,
                };
                Err(create_file_system_error(FileSystemErrorDetails {
                    code: FileSystemErrorCode::NotFound,
                    path: None,
                    message: "not used by this test".to_string(),
                    cause: None,
                }))
            }
        };
    }

    impl zc_contracts::interfaces::file_system_port::FileSystemPort for ReplayedSearches {
        replay_unused!(
            create_directory,
            zc_contracts::interfaces::file_system_port::FileSystemCreateDirectoryRequest,
            zc_contracts::interfaces::file_system_port::FileSystemCreateDirectoryResult
        );
        replay_unused!(
            stat,
            zc_contracts::interfaces::file_system_port::FileSystemStatRequest,
            zc_contracts::interfaces::file_system_port::FileSystemStatResult
        );
        replay_unused!(
            read_text_file,
            zc_contracts::interfaces::file_system_port::FileSystemReadTextRequest,
            zc_contracts::interfaces::file_system_port::FileSystemReadTextResult
        );
        replay_unused!(
            read_binary_file,
            zc_contracts::interfaces::file_system_port::FileSystemReadBytesRequest,
            zc_contracts::interfaces::file_system_port::FileSystemReadBytesResult
        );
        replay_unused!(
            read_text_file_range,
            zc_contracts::interfaces::file_system_port::FileSystemReadTextRangeRequest,
            zc_contracts::interfaces::file_system_port::FileSystemReadTextRangeResult
        );
        replay_unused!(
            write_text_file,
            zc_contracts::interfaces::file_system_port::FileSystemWriteTextRequest,
            zc_contracts::interfaces::file_system_port::FileSystemWriteTextResult
        );
        replay_unused!(
            remove_file,
            zc_contracts::interfaces::file_system_port::FileSystemRemoveFileRequest,
            zc_contracts::interfaces::file_system_port::FileSystemRemoveFileResult
        );
        replay_unused!(
            list_directory,
            zc_contracts::interfaces::file_system_port::FileSystemListDirectoryRequest,
            zc_contracts::interfaces::file_system_port::FileSystemListDirectoryResult
        );

        fn search_files(
            &self,
            _request: &zc_contracts::interfaces::file_system_port::FileSystemSearchFilesRequest,
            _options: &zc_contracts::interfaces::file_system_port::FileSystemOperationOptions,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            zc_contracts::interfaces::file_system_port::FileSystemSearchFilesResult,
            zc_contracts::interfaces::file_system_port::FileSystemPortError,
        > {
            Ok(serde_json::from_value(json!({"path":"/project","pattern":"**/*.rs","durationMs":1,"files":["/project/src/a.rs","/project/src/b.rs"],"numFiles":2,"truncated":false}))
                .expect("the probe's searchFiles result parses"))
        }

        fn search_text(
            &self,
            _request: &zc_contracts::interfaces::file_system_port::FileSystemSearchTextRequest,
            _options: &zc_contracts::interfaces::file_system_port::FileSystemOperationOptions,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            zc_contracts::interfaces::file_system_port::FileSystemSearchTextResult,
            zc_contracts::interfaces::file_system_port::FileSystemPortError,
        > {
            Ok(serde_json::from_value(json!({"path":"/project","pattern":"needle","mode":"files_with_matches","durationMs":1,"files":["/project/notes.txt","/project/src/a.rs"],"entries":[],"numMatches":2,"truncated":false}))
                .expect("the probe's searchText result parses"))
        }
    }

    /// R-T5-REQ-23a, lanes/t5/embedded_search_off_probe.ts: the capability resolved with
    /// `embeddedSearchBranchEnabled: false` is `{"reason":"disabled_by_global_flag",
    /// "useEmbeddedSearchBranch":false}`; one Glob and one Grep call through the original's
    /// executor with that decision (rows `OFF Glob`, `OFF Grep`) give the results below, the same
    /// as with the decision true (rows `ON ...`). Here the executor gets
    /// `embedded_search_branch_enabled: Some(false)` with Bash registered, so only the switch can
    /// turn the decision off; a third entry records the call context's `embedded_search.enabled`.
    #[test]
    fn glob_and_grep_with_the_embedded_search_switch_off_equal_the_original() {
        use crate::tool::registry::{ToolRegistryRegisterOptions, create_tool_registry};
        let registry = create_tool_registry();
        let seen: Arc<Mutex<Vec<Option<bool>>>> = Arc::new(Mutex::new(Vec::new()));
        let mut recorder = echo_entry();
        let seen_sink = Arc::clone(&seen);
        recorder.handler = Arc::new(move |_input: &Value, context| {
            seen_sink.lock().unwrap().push(
                context
                    .embedded_search
                    .as_ref()
                    .map(|embedded| embedded.enabled),
            );
            Ok(json!({}))
        });
        for entry in [
            crate::tool::handlers::glob::glob_tool_entry(),
            crate::tool::handlers::grep::grep_tool_entry(),
            crate::tool::handlers::bash::bash_tool_entry(),
            recorder,
        ] {
            registry.register(
                entry,
                ToolRegistryRegisterOptions {
                    silent_duplicate_warning: Some(true),
                },
            );
        }
        let mut options = options();
        options.registry = registry;
        options.session_id = "s".to_string();
        options.working_directory = Some("/project".to_string());
        options.workspace_root = Some("/project".to_string());
        options.mode = Some(CollaborationMode::Build);
        options.file_system_port = Some(Arc::new(ReplayedSearches));
        options.embedded_search_branch_enabled = Some(false);
        let executor: Arc<dyn ToolExecutor> = create_tool_executor(options);

        let call = |id: &str, name: &str, input: Value| ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: name.to_string(),
            input,
        };
        let glob = executor
            .execute(&call("g1", "Glob", json!({"pattern": "**/*.rs"})), None)
            .unwrap();
        assert!(glob.success);
        assert!(glob.error.is_none());
        assert_eq!(
            glob.output,
            json!({"durationMs":1,"numFiles":2,"filenames":["src/a.rs","src/b.rs"],"truncated":false})
        );
        assert_eq!(
            serde_json::to_value(&glob.model_content).unwrap(),
            json!("src/a.rs\nsrc/b.rs")
        );
        let grep = executor
            .execute(&call("g2", "Grep", json!({"pattern": "needle"})), None)
            .unwrap();
        assert!(grep.success);
        assert!(grep.error.is_none());
        assert_eq!(
            grep.output,
            json!({"mode":"files_with_matches","durationMs":1,"numFiles":2,"filenames":["notes.txt","src/a.rs"],"truncated":false,"numMatches":2})
        );
        assert_eq!(
            serde_json::to_value(&grep.model_content).unwrap(),
            json!("Found 2 files\nnotes.txt\nsrc/a.rs")
        );
        executor
            .execute(&call("e1", "Echo", json!({"text": "x"})), None)
            .unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![Some(false)]);
    }
}
