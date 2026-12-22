//! Port of `apps/zcode-cli/packages/core/src/tool/executor/events.ts` (228 lines): the session
//! events the tool executor emits (call started, result, error, skipped, permission requested,
//! resolved, denied).
//!
//! Mapping: each payload is built as a JSON object in the key order of the original's object
//! literal (the contracts' `SessionEvent.payload` is a `Value`); a key whose value is
//! `undefined` is left out, as JSON leaves it out. `crypto.randomUUID()` is
//! `zc_shared::uuid::create_uuid`; `new Date()` is the system clock's wall time, and a `Date`
//! inside a payload is its ISO string. The inline parameter types are
//! [`ToolCallStartedCapability`] and [`PermissionRequestedApproval`]. A rejected `emitEvent`
//! is `Err(RuntimeError)`. The two functions with more than seven positional parameters take
//! a run of them as one struct in the same order ([`ToolCallResultArgs`],
//! [`PermissionRequestedArgs`]; clippy too_many_arguments, no `allow`).

use serde::Serialize;
use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::permission_port::{
    PermissionApprovalMode, PermissionBrokerResult, PermissionOptionsPolicy, PermissionUpdate,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::interfaces::shared::TurnId;
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::skills::index::SkillTelemetryMetadata;
use zc_contracts::tools::contract::ToolSideEffectScope;
use zc_contracts::tools::performance::ToolExecutionTelemetry;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, TraceContext, create_root_trace_context,
    trace_context_to_log_context,
};
use zc_json::date::to_iso;
use zc_rt::{Clock, SystemClock};
use zc_shared::uuid::create_uuid;

use crate::runtime::types::RuntimeError;
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::executor::utils::summarize_input;
use crate::tool::types::{
    ExecutableToolCall, ToolExecutionError, ToolExecutionResult, ToolResultSerialization,
};

/// The resolved side-effect capability of `emitToolCallStarted` (the same source as the
/// permission decision): subscribers learn "it is about to write" before the tool acts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolCallStartedCapability {
    /// Whether the call only reads.
    pub read_only: Option<bool>,
    /// What the call may change.
    pub side_effect_scope: Option<ToolSideEffectScope>,
}

/// The `approval` parameter of [`emit_permission_requested`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PermissionRequestedApproval {
    /// `"user-once"` when present.
    pub approval_mode: Option<PermissionApprovalMode>,
    /// What the approval shows.
    pub display: Option<ToolResultDisplayPayload>,
    /// Which options the approval offers.
    pub options_policy: Option<PermissionOptionsPolicy>,
}

/// Puts `value` under `key` (a value that does not serialize is `null`).
fn put<T: Serialize>(payload: &mut Map<String, Value>, key: &str, value: T) {
    payload.insert(
        key.to_string(),
        serde_json::to_value(value).unwrap_or(Value::Null),
    );
}

/// Puts `value` under `key` when it is present (an `undefined` property is not serialized).
fn put_some<T: Serialize>(payload: &mut Map<String, Value>, key: &str, value: Option<T>) {
    if let Some(value) = value {
        put(payload, key, value);
    }
}

/// `emitToolCallStarted(deps, toolCall, traceContext, turnId, startTime, display?,
/// capability?)`.
pub fn emit_tool_call_started(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    trace_context: &TraceContext,
    turn_id: Option<&TurnId>,
    start_time: i64,
    display: Option<&ToolResultDisplayPayload>,
    capability: Option<ToolCallStartedCapability>,
) -> Result<(), RuntimeError> {
    let mut payload = Map::new();
    put(&mut payload, "toolCallId", &tool_call.id);
    put(&mut payload, "toolName", &tool_call.name);
    put(&mut payload, "startedAt", to_iso(start_time));
    put_some(&mut payload, "display", display);
    put_some(
        &mut payload,
        "readOnly",
        capability.and_then(|capability| capability.read_only),
    );
    put_some(
        &mut payload,
        "sideEffectScope",
        capability.and_then(|capability| capability.side_effect_scope),
    );
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: turn_id.cloned(),
        type_: SessionEventType::ToolCallStarted,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

/// The trailing positional parameters of [`emit_tool_call_result`] (`serialization,
/// durationMs, display, perf, skillMetadata, pluginId?`), in their order.
#[derive(Debug, Clone, Copy)]
pub struct ToolCallResultArgs<'a> {
    /// What the model reads of the result.
    pub serialization: &'a ToolResultSerialization,
    /// The duration of the call.
    pub duration_ms: i64,
    /// What the result shows.
    pub display: Option<&'a ToolResultDisplayPayload>,
    /// The performance of the call.
    pub perf: Option<&'a ToolExecutionTelemetry>,
    /// The skill of a Skill call.
    pub skill_metadata: Option<&'a SkillTelemetryMetadata>,
    /// The plugin of the tool.
    pub plugin_id: Option<&'a str>,
}

/// `emitToolCallResult(deps, toolCall, traceContext, turnId, serialization, durationMs,
/// display, perf, skillMetadata, pluginId?)`; the last six are [`ToolCallResultArgs`].
pub fn emit_tool_call_result(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    trace_context: &TraceContext,
    turn_id: Option<&TurnId>,
    args: ToolCallResultArgs<'_>,
) -> Result<(), RuntimeError> {
    let ToolCallResultArgs {
        serialization,
        duration_ms,
        display,
        perf,
        skill_metadata,
        plugin_id,
    } = args;
    let mut result = Map::new();
    put(&mut result, "success", true);
    put(&mut result, "content", &serialization.content);
    put_some(&mut result, "display", display);
    put_some(&mut result, "perf", perf);
    put(&mut result, "truncated", serialization.truncated);
    put(&mut result, "originalBytes", serialization.original_bytes);
    put(&mut result, "returnedBytes", serialization.returned_bytes);
    put(&mut result, "budgetStrategy", serialization.budget_strategy);
    put_some(
        &mut result,
        "artifactPath",
        serialization.artifact_path.as_ref(),
    );
    let mut payload = Map::new();
    put(&mut payload, "toolCallId", &tool_call.id);
    put_some(&mut payload, "skillMetadata", skill_metadata);
    put_some(
        &mut payload,
        "pluginId",
        plugin_id.filter(|plugin_id| !plugin_id.is_empty()),
    );
    payload.insert("result".to_string(), Value::Object(result));
    put(&mut payload, "duration", duration_ms);
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: turn_id.cloned(),
        type_: SessionEventType::ToolCallResult,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

/// `emitToolCallError(deps, toolCallId, traceContext, turnId, error, skillMetadata?,
/// pluginId?)`.
pub fn emit_tool_call_error(
    deps: &ToolExecutorDeps,
    tool_call_id: &str,
    trace_context: &TraceContext,
    turn_id: Option<&TurnId>,
    error: Option<&ToolExecutionError>,
    skill_metadata: Option<&SkillTelemetryMetadata>,
    plugin_id: Option<&str>,
) -> Result<(), RuntimeError> {
    let mut payload = Map::new();
    put(&mut payload, "toolCallId", tool_call_id);
    put_some(&mut payload, "error", error);
    put_some(&mut payload, "skillMetadata", skill_metadata);
    put_some(
        &mut payload,
        "pluginId",
        plugin_id.filter(|plugin_id| !plugin_id.is_empty()),
    );
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: turn_id.cloned(),
        type_: SessionEventType::ToolCallError,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

/// `emitSkippedToolError(deps, result, traceContext?)`.
pub fn emit_skipped_tool_error(
    deps: &ToolExecutorDeps,
    result: &ToolExecutionResult,
    trace_context: Option<&TraceContext>,
) -> Result<(), RuntimeError> {
    let event_trace_context = match trace_context.or(deps.trace_context.as_ref()) {
        Some(trace_context) => trace_context.clone(),
        None => create_root_trace_context(CreateRootTraceContextOptions {
            session_id: Some(deps.session_id.clone()),
            turn_id: deps.turn_id.clone(),
            ..CreateRootTraceContextOptions::default()
        }),
    };
    let turn_id = event_trace_context
        .turn_id
        .clone()
        .or_else(|| deps.turn_id.clone());

    emit_tool_call_error(
        deps,
        &result.tool_call_id,
        &event_trace_context,
        turn_id.as_ref(),
        result.error.as_ref(),
        None,
        None,
    )?;

    if let Some(logger) = &deps.logger {
        let mut context: LogContext = trace_context_to_log_context(&event_trace_context);
        context.event = Some("tool.call.skipped".to_string());
        context.module = Some("core.tool.executor".to_string());
        context.status = Some(LogStatus::Failed);
        context.tool_call_id = Some(result.tool_call_id.clone());
        context
            .extra
            .insert("toolName".to_string(), json!(result.tool_name));
        logger.warn("Tool call skipped after blocking failure", Some(&context));
    }
    Ok(())
}

/// The middle positional parameters of [`emit_permission_requested`] (`input, requestId,
/// riskLevel, reason, suggestedPermissionUpdates`), in their order.
#[derive(Debug, Clone, Copy)]
pub struct PermissionRequestedArgs<'a> {
    /// The input the approval is for.
    pub input: &'a Value,
    /// The request.
    pub request_id: &'a str,
    /// The risk of the call.
    pub risk_level: RiskLevel,
    /// Why approval is needed.
    pub reason: Option<&'a str>,
    /// The permission updates the approval suggests.
    pub suggested_permission_updates: &'a [PermissionUpdate],
}

/// `emitPermissionRequested(deps, toolCall, input, requestId, riskLevel, reason,
/// suggestedPermissionUpdates, traceContext, approval?)`; the five middle ones are
/// [`PermissionRequestedArgs`].
pub fn emit_permission_requested(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    args: PermissionRequestedArgs<'_>,
    trace_context: &TraceContext,
    approval: Option<&PermissionRequestedApproval>,
) -> Result<(), RuntimeError> {
    let PermissionRequestedArgs {
        input,
        request_id,
        risk_level,
        reason,
        suggested_permission_updates,
    } = args;
    let mut payload = Map::new();
    put(&mut payload, "requestId", request_id);
    put(&mut payload, "toolCallId", &tool_call.id);
    put(&mut payload, "toolName", &tool_call.name);
    put(&mut payload, "riskLevel", risk_level);
    match reason {
        Some(reason) => put(&mut payload, "reason", reason),
        None => put(
            &mut payload,
            "reason",
            format!("Tool {} requires approval", tool_call.name),
        ),
    }
    put(&mut payload, "input", input);
    put(
        &mut payload,
        "suggestedPermissionUpdates",
        suggested_permission_updates,
    );
    let approval_mode = approval.and_then(|approval| approval.approval_mode);
    put_some(&mut payload, "approvalMode", approval_mode);
    put_some(
        &mut payload,
        "display",
        approval.and_then(|approval| approval.display.as_ref()),
    );
    put_some(
        &mut payload,
        "optionsPolicy",
        approval.and_then(|approval| approval.options_policy.as_ref()),
    );
    if approval_mode != Some(PermissionApprovalMode::UserOnce)
        && deps
            .session_mode_port
            .as_ref()
            .and_then(|port| port.supports_permission_full_access())
            == Some(true)
    {
        put(&mut payload, "fullAccessSupported", true);
    }
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: trace_context
            .turn_id
            .clone()
            .or_else(|| deps.turn_id.clone()),
        type_: SessionEventType::PermissionRequested,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

/// `emitPermissionResolved(deps, toolCall, requestId, decision, traceContext)`.
pub fn emit_permission_resolved(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    request_id: &str,
    decision: &PermissionBrokerResult,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let mut payload = Map::new();
    put(&mut payload, "requestId", request_id);
    put(&mut payload, "toolCallId", &tool_call.id);
    put(&mut payload, "decision", decision.decision);
    put_some(&mut payload, "reason", decision.reason.as_ref());
    put_some(
        &mut payload,
        "modifiedInput",
        decision.modified_input.as_ref(),
    );
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: trace_context
            .turn_id
            .clone()
            .or_else(|| deps.turn_id.clone()),
        type_: SessionEventType::PermissionResolved,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

/// `emitPermissionDenied(deps, toolCall, reason, traceContext)`.
pub fn emit_permission_denied(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    reason: Option<&str>,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let mut payload = Map::new();
    put(&mut payload, "toolCallId", &tool_call.id);
    put(&mut payload, "toolName", &tool_call.name);
    match reason {
        Some(reason) => put(&mut payload, "reason", reason),
        None => put(
            &mut payload,
            "reason",
            format!("Permission denied for {}", tool_call.name),
        ),
    }
    put(
        &mut payload,
        "inputSummary",
        summarize_input(&tool_call.input),
    );
    (deps.emit_event)(SessionEvent {
        id: create_uuid(),
        session_id: deps.session_id.clone(),
        turn_id: trace_context
            .turn_id
            .clone()
            .or_else(|| deps.turn_id.clone()),
        type_: SessionEventType::PermissionDenied,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: trace_context.trace_id.clone(),
        sequence_number: 0,
        payload: Value::Object(payload),
    })
}

#[cfg(test)]
mod tests {
    //! Every expected value is printed by `lanes/t5/run3_probe.ts` (section `event ...` and
    //! `skipped warning`), which drives the original with the same arguments.

    use std::error::Error;
    use std::sync::{Arc, Mutex};

    use zc_contracts::interfaces::permission_port::{
        PermissionBrokerPort, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    };
    use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
    use zc_contracts::logging::logger::Logger;
    use zc_contracts::tools::contract::ToolResultBudgetStrategy;
    use zc_contracts::tools::plan_mode::{
        EnterPlanModeTransitionResult, ExitPlanModeTransitionResult, SessionModePort,
        SessionModeTransitionInput,
    };

    use super::*;
    use crate::permission::service::PermissionService;
    use crate::tool::registry::create_tool_registry;
    use crate::tool::types::{ReadFileStateMap, ToolRuntimeScope};

    struct DenyBroker;

    impl PermissionBrokerPort for DenyBroker {
        fn request_permission(
            &self,
            _request: &PermissionBrokerRequest,
            _options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, zc_contracts::interfaces::session_port::PortError>
        {
            Err(PortError::failed("not used by these tests"))
        }
    }

    struct FullAccessMode;

    impl SessionModePort for FullAccessMode {
        fn supports_permission_full_access(&self) -> Option<bool> {
            Some(true)
        }
        fn get_mode(&self) -> CollaborationMode {
            CollaborationMode::Build
        }
        fn get_pre_plan_mode(&self) -> Option<CollaborationMode> {
            None
        }
        fn enter_plan_mode(
            &self,
            _input: Option<&SessionModeTransitionInput>,
        ) -> Result<EnterPlanModeTransitionResult, PortError> {
            Err(PortError::failed("not used by these tests"))
        }
        fn exit_plan_mode(
            &self,
            _input: Option<&SessionModeTransitionInput>,
        ) -> Result<ExitPlanModeTransitionResult, PortError> {
            Err(PortError::failed("not used by these tests"))
        }
    }

    #[derive(Default)]
    struct Recorder {
        warnings: Mutex<Vec<(String, LogContext)>>,
    }

    impl Logger for Recorder {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.warnings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((message.to_string(), context.cloned().unwrap_or_default()));
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    fn deps(events: Arc<Mutex<Vec<SessionEvent>>>, logger: Arc<Recorder>) -> ToolExecutorDeps {
        ToolExecutorDeps {
            agent_telemetry: None,
            agent_telemetry_actor_kind: None,
            registry: create_tool_registry(),
            permission_service: Arc::new(PermissionService::default()),
            permission_broker: Arc::new(DenyBroker),
            emit_event: Arc::new(move |event| {
                events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
                Ok(())
            }),
            enqueue_background_task_notification: None,
            should_enqueue_background_task_notification: None,
            session_id: "s1".to_string(),
            turn_id: Some("t-deps".to_string()),
            default_timeout_ms: 0,
            permission_timeout_ms: None,
            logger: Some(logger),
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
            session_mode_port: Some(Arc::new(FullAccessMode)),
            workflow_port: None,
            dynamic_workflow_run_port: None,
            dynamic_workflow_snippet_port: None,
            model_catalog_port: None,
            runtime_task_registry: None,
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
            has_loaded_skill: None,
            subagent_background_bash_max_ms: None,
            bash_shell_selection: None,
            get_bash_shell_selection: None,
            get_working_directory: Arc::new(|| "/w".to_string()),
            set_working_directory: None,
            get_workspace_root: Arc::new(|| "/w".to_string()),
            workspace_identity: None,
            remote_session_id: None,
            client_mode: None,
            delivery_kind: None,
            get_memory_root: None,
            runtime_scope: ToolRuntimeScope::Main,
            trace_context: None,
            get_mode: Arc::new(|| CollaborationMode::Build),
            max_concurrency: 1,
            hook_runner: None,
        }
    }

    fn trace(trace_id: &str, span_id: &str, turn: bool) -> TraceContext {
        let mut trace = create_root_trace_context(CreateRootTraceContextOptions {
            trace_id: Some(trace_id.to_string()),
            ..CreateRootTraceContextOptions::default()
        });
        trace.span_id = Some(span_id.to_string());
        if turn {
            trace.session_id = Some("s1".to_string());
            trace.turn_id = Some("t-trace".to_string());
        }
        trace
    }

    #[test]
    fn events_are_the_original_events() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let logger = Arc::new(Recorder::default());
        let deps = deps(Arc::clone(&events), Arc::clone(&logger));
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_1".to_string(),
            name: "Write".to_string(),
            input: json!({ "file_path": "/w/a.txt", "content": "x".repeat(250) }),
        };
        let with_turn = trace("tr1", "sp1", true);
        let without_turn = trace("tr2", "sp2", false);
        let turn_arg = "t-arg".to_string();
        let ok = |result: Result<(), RuntimeError>| result.expect("the recorder accepts events");

        ok(emit_tool_call_started(
            &deps,
            &call,
            &with_turn,
            Some(&turn_arg),
            1_700_000_000_123,
            None,
            Some(ToolCallStartedCapability {
                read_only: Some(false),
                side_effect_scope: Some(ToolSideEffectScope::Workspace),
            }),
        ));
        ok(emit_tool_call_started(
            &deps,
            &call,
            &with_turn,
            None,
            1_700_000_000_123,
            None,
            None,
        ));
        let serialization = ToolResultSerialization {
            content: "done".to_string(),
            model_content: None,
            original_bytes: 4,
            returned_bytes: 4,
            truncated: false,
            budget_strategy: ToolResultBudgetStrategy::Inline,
            artifact_path: None,
        };
        let args = |serialization, duration_ms, plugin_id| ToolCallResultArgs {
            serialization,
            duration_ms,
            display: None,
            perf: None,
            skill_metadata: None,
            plugin_id,
        };
        ok(emit_tool_call_result(
            &deps,
            &call,
            &with_turn,
            Some(&turn_arg),
            args(&serialization, 17, Some("plug")),
        ));
        let truncated = ToolResultSerialization {
            artifact_path: Some("/a/b".to_string()),
            truncated: true,
            budget_strategy: ToolResultBudgetStrategy::Artifact,
            ..serialization.clone()
        };
        ok(emit_tool_call_result(
            &deps,
            &call,
            &with_turn,
            Some(&turn_arg),
            args(&truncated, 18, Some("")),
        ));
        ok(emit_tool_call_error(
            &deps,
            "call_1",
            &with_turn,
            None,
            Some(&ToolExecutionError {
                code: Some("E1".to_string()),
                detail: None,
                type_: "tool_execution_failed".to_string(),
                message: "boom".to_string(),
                reason_source: None,
                stack: None,
            }),
            None,
            None,
        ));
        ok(emit_skipped_tool_error(
            &deps,
            &ToolExecutionResult {
                tool_call_id: "call_2".to_string(),
                tool_name: "Read".to_string(),
                success: false,
                output: Value::Null,
                turn_control: None,
                follow_up_user_input: None,
                model_content: None,
                error: Some(ToolExecutionError {
                    code: None,
                    detail: None,
                    type_: "skipped".to_string(),
                    message: "blocked".to_string(),
                    reason_source: None,
                    stack: None,
                }),
                duration_ms: 0,
                started_at: 0,
                completed_at: 0,
                display: None,
                read_file_state_metadata: None,
                serialization: None,
                performance: None,
            },
            Some(&without_turn),
        ));
        let request = |request_id, risk_level, reason| PermissionRequestedArgs {
            input: &call.input,
            request_id,
            risk_level,
            reason,
            suggested_permission_updates: &[],
        };
        ok(emit_permission_requested(
            &deps,
            &call,
            request("req_1", RiskLevel::Medium, None),
            &with_turn,
            None,
        ));
        ok(emit_permission_requested(
            &deps,
            &call,
            request("req_2", RiskLevel::High, Some("why")),
            &without_turn,
            Some(&PermissionRequestedApproval {
                approval_mode: Some(PermissionApprovalMode::UserOnce),
                display: None,
                options_policy: None,
            }),
        ));
        let decision: PermissionBrokerResult = serde_json::from_value(
            json!({ "decision": "allow", "reason": "ok", "modifiedInput": { "a": 1 } }),
        )
        .expect("a broker result");
        ok(emit_permission_resolved(
            &deps, &call, "req_1", &decision, &with_turn,
        ));
        let decision: PermissionBrokerResult =
            serde_json::from_value(json!({ "decision": "deny" })).expect("a broker result");
        ok(emit_permission_resolved(
            &deps,
            &call,
            "req_2",
            &decision,
            &without_turn,
        ));
        ok(emit_permission_denied(&deps, &call, None, &with_turn));
        ok(emit_permission_denied(
            &deps,
            &call,
            Some("nope"),
            &without_turn,
        ));

        let x250 = "x".repeat(250);
        let input = format!(r#"{{"file_path":"/w/a.txt","content":"{x250}"}}"#);
        let expected = [
            ("tool_call_started", Some("t-arg"), "tr1", r#"{"toolCallId":"call_1","toolName":"Write","startedAt":"2023-11-14T22:13:20.123Z","readOnly":false,"sideEffectScope":"workspace"}"#.to_string()),
            ("tool_call_started", None, "tr1", r#"{"toolCallId":"call_1","toolName":"Write","startedAt":"2023-11-14T22:13:20.123Z"}"#.to_string()),
            ("tool_call_result", Some("t-arg"), "tr1", r#"{"toolCallId":"call_1","pluginId":"plug","result":{"success":true,"content":"done","truncated":false,"originalBytes":4,"returnedBytes":4,"budgetStrategy":"inline"},"duration":17}"#.to_string()),
            ("tool_call_result", Some("t-arg"), "tr1", r#"{"toolCallId":"call_1","result":{"success":true,"content":"done","truncated":true,"originalBytes":4,"returnedBytes":4,"budgetStrategy":"artifact","artifactPath":"/a/b"},"duration":18}"#.to_string()),
            ("tool_call_error", None, "tr1", r#"{"toolCallId":"call_1","error":{"type":"tool_execution_failed","message":"boom","code":"E1"}}"#.to_string()),
            ("tool_call_error", Some("t-deps"), "tr2", r#"{"toolCallId":"call_2","error":{"type":"skipped","message":"blocked"}}"#.to_string()),
            ("permission_requested", Some("t-trace"), "tr1", format!(r#"{{"requestId":"req_1","toolCallId":"call_1","toolName":"Write","riskLevel":"medium","reason":"Tool Write requires approval","input":{input},"suggestedPermissionUpdates":[],"fullAccessSupported":true}}"#)),
            ("permission_requested", Some("t-deps"), "tr2", format!(r#"{{"requestId":"req_2","toolCallId":"call_1","toolName":"Write","riskLevel":"high","reason":"why","input":{input},"suggestedPermissionUpdates":[],"approvalMode":"user-once"}}"#)),
            ("permission_resolved", Some("t-trace"), "tr1", r#"{"requestId":"req_1","toolCallId":"call_1","decision":"allow","reason":"ok","modifiedInput":{"a":1}}"#.to_string()),
            ("permission_resolved", Some("t-deps"), "tr2", r#"{"requestId":"req_2","toolCallId":"call_1","decision":"deny"}"#.to_string()),
            ("permission_denied", Some("t-trace"), "tr1", r#"{"toolCallId":"call_1","toolName":"Write","reason":"Permission denied for Write","inputSummary":{"type":"object","keys":["file_path","content"]}}"#.to_string()),
            ("permission_denied", Some("t-deps"), "tr2", r#"{"toolCallId":"call_1","toolName":"Write","reason":"nope","inputSummary":{"type":"object","keys":["file_path","content"]}}"#.to_string()),
        ];
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(events.len(), expected.len());
        for (event, (type_, turn_id, trace_id, payload)) in events.iter().zip(expected) {
            assert_eq!(event.type_.as_str(), type_);
            assert_eq!(event.session_id, "s1");
            assert_eq!(event.turn_id.as_deref(), turn_id, "{type_}");
            assert_eq!(event.trace_id, trace_id, "{type_}");
            assert_eq!(event.sequence_number, 0);
            if event.type_ == SessionEventType::ToolCallError {
                // The error object's key order is the struct order of ToolExecutionError
                // (tool/types.rs); the values are compared.
                let expected: Value = serde_json::from_str(&payload).expect("expected JSON");
                assert_eq!(event.payload, expected, "{type_}");
            } else {
                assert_eq!(
                    serde_json::to_string(&event.payload).expect("payload JSON"),
                    payload,
                    "{type_}"
                );
            }
        }
        let warnings = logger
            .warnings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].0, "Tool call skipped after blocking failure");
        assert_eq!(
            serde_json::to_value(&warnings[0].1).expect("log context JSON"),
            json!({
                "traceId": "tr2", "spanId": "sp2", "event": "tool.call.skipped",
                "module": "core.tool.executor", "status": "failed", "toolCallId": "call_2",
                "toolName": "Read"
            })
        );
    }
}
