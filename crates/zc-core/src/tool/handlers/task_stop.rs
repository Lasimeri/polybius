//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/task-stop.ts`: the TaskStop tool,
//! which stops a running background task through the runtime's background task control.
//!
//! Differences:
//! - The control port's types (`BackgroundTaskControlPort`, its options and result) are in the
//!   original's `tool/types.ts`, a file of another lane; they are defined here, beside their
//!   only caller.
//! - The handler finds the control port through
//!   [`crate::tool::handlers::bash_background_lifecycle::runtime_task_ports`] (the seam
//!   described there), not as `context.backgroundTaskControlPort`.
//! - `strict: true` is the only value the original's options allow; it is a plain `bool` here.
//! - The entry's `capability`, `permission`, `resultBudget` and `trace` are the declaration's;
//!   `timeout` (10 s, no override) too.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::task_stop::{
    TASK_STOP_TOOL_NAME, TaskStopInput, TaskStopOutput, task_stop_input_json_schema,
    task_stop_input_schema, task_stop_output_json_schema, task_stop_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use super::bash_background_lifecycle::runtime_task_ports;
use crate::runtime_task::registry::RuntimeTaskStopInitiator;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_TASK_STOP_MODEL_BYTES: i64 = 100_000;
const TASK_STOP_LOOKUP_FAILURE_GUIDANCE: &str = "This lookup failure does not mean the task has completed or stopped; use the full task_id returned when the task started to stop it.";

/// The description the provider sees (the request uses `metadata.description`; a short internal
/// text would hide the parameters, the result and when to use the tool).
pub const TASK_STOP_PROVIDER_DESCRIPTION: &str = "\n- Stops a running background task by its ID\n- Takes a task_id parameter identifying the task to stop\n- Returns a success or failure status\n- Use this tool when you need to terminate a long-running task\n";

/// How a stop is asked for (`BackgroundTaskControlStopOptions`).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskControlStopOptions {
    /// Who stops it: TaskStop says `Model`; the terminal notification words itself by it.
    pub initiator: Option<RuntimeTaskStopInitiator>,
    /// Always `true` (a task that already ended is a failure, not a success).
    pub strict: bool,
    /// The trace.
    pub trace_context: Option<TraceContext>,
}

/// Why a stop failed (`BackgroundTaskControlStopResult.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundTaskControlStopFailure {
    /// `"background_task_cancel_not_supported"`
    CancelNotSupported,
    /// `"background_task_not_found"`
    NotFound,
    /// `"background_task_not_running"`
    NotRunning,
}

impl BackgroundTaskControlStopFailure {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            BackgroundTaskControlStopFailure::CancelNotSupported => {
                "background_task_cancel_not_supported"
            }
            BackgroundTaskControlStopFailure::NotFound => "background_task_not_found",
            BackgroundTaskControlStopFailure::NotRunning => "background_task_not_running",
        }
    }
}

/// What a stop did (`BackgroundTaskControlStopResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskControlStopResult {
    /// The task's command (or an agent's description).
    pub command: Option<String>,
    /// The stop was accepted.
    pub ok: bool,
    /// Why not.
    pub reason: Option<BackgroundTaskControlStopFailure>,
    /// The task's status.
    pub status: Option<String>,
    /// The task.
    pub task_id: String,
    /// The task's type.
    pub type_: Option<String>,
}

/// Stops background tasks of the runtime (`BackgroundTaskControlPort`).
pub trait BackgroundTaskControlPort: Send + Sync {
    /// Stops `task_id` (blocking).
    fn stop_background_task(
        &self,
        task_id: &str,
        options: &BackgroundTaskControlStopOptions,
    ) -> Result<BackgroundTaskControlStopResult, ToolError>;
}

/// `taskStopHandler`.
pub fn task_stop_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&task_stop_input_schema(), input)
        .map_err(|error| task_stop_error(&error.to_string(), 1, Vec::new(), context))?;
    let parsed: TaskStopInput = serde_json::from_value(parsed)
        .map_err(|error| task_stop_error(&error.to_string(), 1, Vec::new(), context))?;
    // `task_id ?? shell_id`, and an empty id is missing.
    let Some(task_id) = parsed
        .task_id
        .or(parsed.shell_id)
        .filter(|task_id| !task_id.is_empty())
    else {
        return Err(task_stop_error(
            "Missing required parameter: task_id",
            1,
            Vec::new(),
            context,
        ));
    };
    let Some(control) = runtime_task_ports(context).and_then(|ports| ports.background_task_control)
    else {
        let mut error_context = Map::new();
        error_context.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.clone()),
        );
        error_context.insert("toolName".to_string(), Value::from(TASK_STOP_TOOL_NAME));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Background task control is not configured for TaskStop",
            Some(CreateCoreErrorOptions {
                context: Some(error_context),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let result = control.stop_background_task(
        &task_id,
        &BackgroundTaskControlStopOptions {
            // The model stopped it: the terminal notification says "stopped by you".
            initiator: Some(RuntimeTaskStopInitiator::Model),
            strict: true,
            trace_context: None,
        },
    )?;
    if !result.ok {
        let string = |value: &Option<String>| value.clone().map(Value::from);
        let reason = result.reason.map(|reason| Value::from(reason.as_str()));
        return Err(match result.reason {
            Some(BackgroundTaskControlStopFailure::NotRunning) => task_stop_error(
                &format!(
                    "Task {task_id} is not running (status: {})",
                    result.status.as_deref().unwrap_or("unknown")
                ),
                3,
                vec![
                    ("status", string(&result.status)),
                    ("taskId", Some(Value::from(task_id.clone()))),
                    ("taskType", string(&result.type_)),
                ],
                context,
            ),
            Some(BackgroundTaskControlStopFailure::CancelNotSupported) => task_stop_error(
                &format!("Task {task_id} cannot be stopped"),
                1,
                vec![
                    ("reason", reason),
                    ("status", string(&result.status)),
                    ("taskId", Some(Value::from(task_id.clone()))),
                    ("taskType", string(&result.type_)),
                ],
                context,
            ),
            // A bare "not found" is easily read as "stopped": say that the lookup failed and
            // that the full id is needed.
            _ => task_stop_error(
                &format!("Invalid task ID \"{task_id}\". {TASK_STOP_LOOKUP_FAILURE_GUIDANCE}"),
                1,
                vec![
                    ("reason", reason),
                    ("taskId", Some(Value::from(task_id.clone()))),
                    ("taskType", string(&result.type_)),
                ],
                context,
            ),
        });
    }
    let task_type = result
        .type_
        .clone()
        .unwrap_or_else(|| "background_task".to_string());
    let output = TaskStopOutput {
        message: format!(
            "Successfully stopped task: {} ({})",
            result.task_id,
            result.command.as_deref().unwrap_or(&task_type)
        ),
        task_id: result.task_id.clone(),
        task_type,
        command: result.command.filter(|command| !command.is_empty()),
    };
    serde_json::to_value(output)
        .map_err(|error| task_stop_error(&error.to_string(), 1, Vec::new(), context))
}

/// `taskStopToolEntry`.
pub fn task_stop_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Stop a running background task by ID".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: task_stop_input_json_schema(),
            output_schema: task_stop_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "backgroundTask.stop".to_string(),
                reason: "TaskStop stops a running background task in the current runtime"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_TASK_STOP_MODEL_BYTES,
                max_model_bytes: MAX_TASK_STOP_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_TASK_STOP_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 10_000,
                    max_ms: Some(10_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "TaskStop was cancelled before the stop request completed"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: vec!["KillShell".to_string(), "KillBash".to_string()],
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some("kill a running background task".to_string()),
            name: TASK_STOP_TOOL_NAME.to_string(),
            description: Some(TASK_STOP_PROVIDER_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(10_000),
            max_output_bytes: Some(MAX_TASK_STOP_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(task_stop_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_task_stop_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(task_stop_input_schema()),
        runtime_output_schema: Some(task_stop_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

/// `formatTaskStopModelContent`: the output as JSON, in the schema's key order.
pub fn format_task_stop_model_content(output: &Value) -> ModelMessageContent {
    let parsed = zc_schema::zod3::parse(&task_stop_output_schema(), output)
        .unwrap_or_else(|_| output.clone());
    ModelMessageContent::Text(zc_json::stringify::to_string(&parsed))
}

/// `taskStopError`: a recoverable `tool_execution_failed` error whose context is `fields` (absent
/// values left out), then `code` and `toolName`.
fn task_stop_error(
    message: &str,
    code: i64,
    fields: Vec<(&str, Option<Value>)>,
    context: &ToolExecutionContext,
) -> ToolError {
    let mut error_context = Map::new();
    for (key, value) in fields {
        if let Some(value) = value {
            error_context.insert(key.to_string(), value);
        }
    }
    error_context.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    error_context.insert("code".to_string(), Value::from(code));
    error_context.insert("toolName".to_string(), Value::from(TASK_STOP_TOOL_NAME));
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(error_context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}
