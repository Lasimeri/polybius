//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/plan-mode.ts`: the EnterPlanMode and
//! ExitPlanMode tools.
//!
//! Both switch the session's plan flag through `context.session_mode_port` (the contracts'
//! `SessionModePort`). EnterPlanMode needs no approval (the permission service allows it,
//! `tool.plan.enter`); ExitPlanMode needs the user's approval of the plan (the service asks,
//! `tool.userInteraction`, and denies it outside plan mode, `mode.plan.exitOnly`). Before the
//! switch, ExitPlanMode keeps the approved plan in `<workspace>/.zcode/plans/plan-<session>.md`
//! when the context has a file system; a failed write is ignored, a cancelled one cancels the
//! call, as in the TypeScript.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::plan_mode::{
    ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME, SessionModePort,
    SessionModeTransitionInput, enter_plan_mode_input_json_schema, enter_plan_mode_input_schema,
    enter_plan_mode_output_json_schema, enter_plan_mode_output_schema,
    exit_plan_mode_input_json_schema, exit_plan_mode_input_schema,
    exit_plan_mode_output_json_schema, exit_plan_mode_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::helpers::plan_file_continuity::{PlanFileError, write_approved_plan_file};
use crate::tool::handlers::plan_mode_prompts::{
    EnterPlanModeDescriptionOptions, create_enter_plan_mode_provider_description,
    enter_plan_mode_provider_description, exit_plan_mode_model_instructions,
};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_PLAN_MODE_MODEL_BYTES: i64 = 100_000;

const ENTER_CANCELLED: &str = "EnterPlanMode was cancelled before plan mode was entered";
const EXIT_CANCELLED: &str = "ExitPlanMode was cancelled before plan mode was exited";

/// The EnterPlanMode handler: switches plan mode on.
pub fn enter_plan_mode_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    zc_schema::zod3::parse(&enter_plan_mode_input_schema(), input)
        .map_err(|error| failed(&format!("EnterPlanMode input is invalid: {error}")))?;
    let port = session_mode_port(context, ENTER_PLAN_MODE_TOOL_NAME)?;
    let transition = port
        .enter_plan_mode(Some(&transition_input(context)))
        .map_err(|error| port_failure(error, ENTER_CANCELLED))?;
    let mut output = Map::new();
    output.insert(
        "message".to_string(),
        Value::from("Entered plan mode. You should now focus on exploring the codebase and designing an implementation approach."),
    );
    output.insert("mode".to_string(), Value::from(transition.mode.as_str()));
    output.insert(
        "previousMode".to_string(),
        Value::from(transition.previous_mode.as_str()),
    );
    if let Some(plan_enabled) = transition.plan_enabled {
        output.insert("planEnabled".to_string(), Value::Bool(plan_enabled));
    }
    if let Some(previous) = transition.previous_plan_enabled {
        output.insert("previousPlanEnabled".to_string(), Value::Bool(previous));
    }
    Ok(Value::Object(output))
}

/// The ExitPlanMode handler: keeps the plan file, switches plan mode off and hands the
/// approved plan back.
pub fn exit_plan_mode_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&exit_plan_mode_input_schema(), input)
        .map_err(|error| failed(&format!("ExitPlanMode input is invalid: {error}")))?;
    let port = session_mode_port(context, EXIT_PLAN_MODE_TOOL_NAME)?;
    let plan_enabled = port
        .is_plan_enabled()
        .unwrap_or_else(|| port.get_mode().as_str() == "plan");
    if !plan_enabled {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert(
            "toolName".to_string(),
            Value::from(EXIT_PLAN_MODE_TOOL_NAME),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::InvalidStateTransition,
            "You are not in plan mode. This tool is only for exiting plan mode after writing a plan. If your plan was already approved, continue with implementation.",
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    let plan = parsed
        .get("plan")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    persist_approved_plan_file_before_exit_plan_mode(context, &plan)?;
    let transition = port
        .exit_plan_mode(Some(&transition_input(context)))
        .map_err(|error| port_failure(error, EXIT_CANCELLED))?;
    let mut output = Map::new();
    if let Some(allowed_prompts) = parsed.get("allowedPrompts") {
        output.insert("allowedPrompts".to_string(), allowed_prompts.clone());
    }
    output.insert("approved".to_string(), Value::Bool(true));
    if let Some(plan_enabled) = transition.plan_enabled {
        output.insert("planEnabled".to_string(), Value::Bool(plan_enabled));
    }
    if let Some(previous) = transition.previous_plan_enabled {
        output.insert("previousPlanEnabled".to_string(), Value::Bool(previous));
    }
    output.insert("mode".to_string(), Value::from(transition.mode.as_str()));
    output.insert("plan".to_string(), Value::from(plan));
    output.insert(
        "previousMode".to_string(),
        Value::from(transition.previous_mode.as_str()),
    );
    Ok(Value::Object(output))
}

/// The EnterPlanMode entry (the description without the embedded-search branch).
pub fn enter_plan_mode_tool_entry() -> ToolEntry {
    plan_mode_entry(PlanModeEntrySpec {
        capability: "Enter read-only planning mode before implementation",
        requires_user_interaction: false,
        name: ENTER_PLAN_MODE_TOOL_NAME,
        search_hint: "switch to plan mode to design an approach before coding",
        description: enter_plan_mode_provider_description(),
        needs_approval: false,
        permission: ("plan.enter", "EnterPlanMode changes session mode to plan"),
        cancelled: ENTER_CANCELLED,
        handler: Arc::new(enter_plan_mode_handler),
        format: format_enter_plan_mode_model_content,
        schemas: (
            enter_plan_mode_input_json_schema(),
            enter_plan_mode_output_json_schema(),
            enter_plan_mode_input_schema(),
            enter_plan_mode_output_schema(),
        ),
    })
}

/// EnterPlanMode with the description of the given search branch.
pub fn create_enter_plan_mode_tool_entry(options: EnterPlanModeDescriptionOptions) -> ToolEntry {
    let mut entry = enter_plan_mode_tool_entry();
    entry.metadata.description = Some(create_enter_plan_mode_provider_description(options));
    entry
}

/// The ExitPlanMode entry.
pub fn exit_plan_mode_tool_entry() -> ToolEntry {
    plan_mode_entry(PlanModeEntrySpec {
        capability: "Request user approval for the plan and exit planning mode before coding",
        requires_user_interaction: true,
        name: EXIT_PLAN_MODE_TOOL_NAME,
        search_hint: "present plan for approval and start coding (plan mode only)",
        description: exit_plan_mode_model_instructions()[0].to_string(),
        needs_approval: true,
        permission: (
            "plan.exit",
            "ExitPlanMode changes session mode after user plan approval",
        ),
        cancelled: EXIT_CANCELLED,
        handler: Arc::new(exit_plan_mode_handler),
        format: format_exit_plan_mode_model_content,
        schemas: (
            exit_plan_mode_input_json_schema(),
            exit_plan_mode_output_json_schema(),
            exit_plan_mode_input_schema(),
            exit_plan_mode_output_schema(),
        ),
    })
}

/// What tells the two entries apart.
struct PlanModeEntrySpec {
    capability: &'static str,
    requires_user_interaction: bool,
    name: &'static str,
    search_hint: &'static str,
    description: String,
    needs_approval: bool,
    permission: (&'static str, &'static str),
    cancelled: &'static str,
    handler: crate::tool::types::ToolHandler,
    format: fn(&Value) -> String,
    schemas: (
        zc_contracts::model::index::JsonSchema,
        zc_contracts::model::index::JsonSchema,
        zc_schema::Schema,
        zc_schema::Schema,
    ),
}

fn plan_mode_entry(spec: PlanModeEntrySpec) -> ToolEntry {
    let (input_json, output_json, input_schema, output_schema) = spec.schemas;
    let format = spec.format;
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: spec.capability.to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: input_json,
            output_schema: output_json,
            strict: None,
            requires_user_interaction: Some(spec.requires_user_interaction),
            // `planModePermission`.
            permission: ToolPermissionSpec {
                permission: spec.permission.0.to_string(),
                reason: spec.permission.1.to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: spec.needs_approval,
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            // `planModeResultBudget`.
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_PLAN_MODE_MODEL_BYTES,
                max_model_bytes: MAX_PLAN_MODE_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_PLAN_MODE_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            // `planModeTimeout`.
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: Some(30_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: spec.cancelled.to_string(),
            },
            // `planModeTracePolicy`.
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some(spec.search_hint.to_string()),
            name: spec.name.to_string(),
            description: Some(spec.description),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: Some(spec.requires_user_interaction),
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_PLAN_MODE_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: spec.needs_approval,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: spec.handler,
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(move |output: &Value| {
            ModelMessageContent::Text(format(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(input_schema),
        runtime_output_schema: Some(output_schema),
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

/// The port, or the TypeScript's configuration error (`assertSessionModePort`).
fn session_mode_port<'a>(
    context: &'a ToolExecutionContext,
    tool_name: &str,
) -> Result<&'a Arc<dyn SessionModePort>, ToolError> {
    context.session_mode_port.as_ref().ok_or_else(|| {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(tool_name));
        Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            &format!("SessionModePort is not configured for {tool_name}"),
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        ))
    })
}

/// The trace of the call (`createPlanModeToolTraceContext`).
fn trace_context(context: &ToolExecutionContext) -> TraceContext {
    TraceContext {
        trace_id: context.trace_id.clone(),
        query_id: None,
        span_id: context.span_id.clone(),
        parent_span_id: context.parent_span_id.clone(),
        parent_id: None,
        session_id: None,
        turn_id: context.turn_id.clone(),
        attributes: None,
    }
}

fn transition_input(context: &ToolExecutionContext) -> SessionModeTransitionInput {
    SessionModeTransitionInput {
        tool_call_id: Some(context.tool_call_id.clone()),
        trace_context: Some(trace_context(context)),
    }
}

/// Keeps the approved plan before plan mode ends. Only a cancellation fails the call.
fn persist_approved_plan_file_before_exit_plan_mode(
    context: &ToolExecutionContext,
    plan: &str,
) -> Result<(), ToolError> {
    let Some(file_system_port) = &context.file_system_port else {
        return Ok(());
    };
    let written = write_approved_plan_file(
        file_system_port.as_ref(),
        plan,
        &context.session_id,
        Some(trace_context(context)),
        &context.workspace_root,
        &context.cancel,
    );
    match written {
        Err(PlanFileError::Cancelled) => Err(cancelled(EXIT_CANCELLED)),
        Err(_) if context.cancel.is_cancelled() => Err(cancelled(EXIT_CANCELLED)),
        _ => Ok(()),
    }
}

/// What the model reads after EnterPlanMode.
pub fn format_enter_plan_mode_model_content(output: &Value) -> String {
    let message = output
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("undefined");
    format!(
        "{message}

In plan mode, you should:
1. Thoroughly explore the codebase to understand existing patterns
2. Identify similar features and architectural approaches
3. Consider multiple approaches and their trade-offs
4. Use AskUserQuestion if you need to clarify the approach
5. Design a concrete implementation strategy
6. When ready, use ExitPlanMode to present your plan for approval

Remember: DO NOT write or edit any files yet. This is a read-only exploration and planning phase."
    )
}

/// What the model reads after ExitPlanMode: the approved plan, trimmed.
pub fn format_exit_plan_mode_model_content(output: &Value) -> String {
    let plan = output
        .get("plan")
        .and_then(Value::as_str)
        .map(|plan| plan.trim_matches(zc_json::number::is_js_whitespace))
        .unwrap_or_default();
    if plan.is_empty() {
        return "User has approved exiting plan mode. You can now proceed.".to_string();
    }
    format!(
        "User has approved your plan. You can now start coding. Start with updating your todo list if applicable.

## Approved Plan:
{plan}"
    )
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn cancelled(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolCancelled,
        message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// A failed mode switch: the port's message reaches the model, a cancelled one is the tool's
/// cancellation.
fn port_failure(error: PortError, cancelled_message: &str) -> ToolError {
    match error {
        PortError::Cancelled(_) => cancelled(cancelled_message),
        PortError::Unsupported { method } => {
            failed(&format!("{method} is not supported by the session"))
        }
        PortError::Failed { message, .. } => failed(&message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use zc_contracts::interfaces::session_port::CollaborationMode;
    use zc_contracts::tools::plan_mode::{
        EnterPlanModeTransitionResult, ExitPlanModeTransitionResult,
    };
    use zc_rt::CancelToken;

    /// The probe's port: build mode with a plan flag.
    struct Port(Mutex<bool>);

    impl SessionModePort for Port {
        fn is_plan_enabled(&self) -> Option<bool> {
            Some(*self.0.lock().unwrap())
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
            let previous = std::mem::replace(&mut *self.0.lock().unwrap(), true);
            Ok(EnterPlanModeTransitionResult {
                mode: CollaborationMode::Build,
                previous_mode: CollaborationMode::Build,
                plan_enabled: Some(true),
                previous_plan_enabled: Some(previous),
            })
        }
        fn exit_plan_mode(
            &self,
            _input: Option<&SessionModeTransitionInput>,
        ) -> Result<ExitPlanModeTransitionResult, PortError> {
            *self.0.lock().unwrap() = false;
            Ok(ExitPlanModeTransitionResult {
                mode: CollaborationMode::Build,
                previous_mode: CollaborationMode::Build,
                plan_enabled: Some(false),
                previous_plan_enabled: Some(true),
            })
        }
    }

    fn context(port: Option<Arc<dyn SessionModePort>>) -> ToolExecutionContext {
        let mut context =
            ToolExecutionContext::new("call_1", "sess_1", "/w", "/w", CancelToken::new());
        context.trace_id = "t".to_string();
        context.session_mode_port = port;
        context
    }

    /// Outputs, refusals and model texts the original printed (lanes/t3/block_a_probe.ts,
    /// `enter` and `exit` lines).
    #[test]
    fn enter_and_exit_answer_as_the_original() {
        let missing = enter_plan_mode_handler(&json!({}), &context(None)).unwrap_err();
        assert_eq!(
            missing.message,
            "SessionModePort is not configured for EnterPlanMode"
        );
        let port: Arc<dyn SessionModePort> = Arc::new(Port(Mutex::new(false)));
        let context = context(Some(port));
        let not_in_plan = exit_plan_mode_handler(&json!({"plan": "x"}), &context).unwrap_err();
        assert_eq!(not_in_plan.type_, CoreErrorType::InvalidStateTransition);
        assert_eq!(
            not_in_plan.message,
            "You are not in plan mode. This tool is only for exiting plan mode after writing a plan. If your plan was already approved, continue with implementation."
        );
        let entered = enter_plan_mode_handler(&json!({}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&entered),
            r#"{"message":"Entered plan mode. You should now focus on exploring the codebase and designing an implementation approach.","mode":"build","previousMode":"build","planEnabled":true,"previousPlanEnabled":false}"#
        );
        assert_eq!(
            format_enter_plan_mode_model_content(&entered),
            "Entered plan mode. You should now focus on exploring the codebase and designing an implementation approach.\n\nIn plan mode, you should:\n1. Thoroughly explore the codebase to understand existing patterns\n2. Identify similar features and architectural approaches\n3. Consider multiple approaches and their trade-offs\n4. Use AskUserQuestion if you need to clarify the approach\n5. Design a concrete implementation strategy\n6. When ready, use ExitPlanMode to present your plan for approval\n\nRemember: DO NOT write or edit any files yet. This is a read-only exploration and planning phase."
        );
        let exited =
            exit_plan_mode_handler(&json!({"plan": "  1. Do it\n2. Test it  "}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&exited),
            r#"{"approved":true,"planEnabled":false,"previousPlanEnabled":true,"mode":"build","plan":"  1. Do it\n2. Test it  ","previousMode":"build"}"#
        );
        assert_eq!(
            format_exit_plan_mode_model_content(&exited),
            "User has approved your plan. You can now start coding. Start with updating your todo list if applicable.\n\n## Approved Plan:\n1. Do it\n2. Test it"
        );
        assert_eq!(
            format_exit_plan_mode_model_content(&json!({"plan": "   ", "approved": true})),
            "User has approved exiting plan mode. You can now proceed."
        );
    }

    #[test]
    fn the_entries_declare_the_originals_capabilities() {
        let enter = enter_plan_mode_tool_entry();
        assert!(!enter.metadata.needs_approval);
        assert_eq!(enter.declaration.permission.permission, "plan.enter");
        assert_eq!(enter.metadata.requires_user_interaction, Some(false));
        let exit = exit_plan_mode_tool_entry();
        assert!(exit.metadata.needs_approval);
        assert_eq!(exit.declaration.requires_user_interaction, Some(true));
        assert_eq!(
            exit.metadata.search_hint.as_deref(),
            Some("present plan for approval and start coding (plan mode only)")
        );
        let embedded = create_enter_plan_mode_tool_entry(EnterPlanModeDescriptionOptions {
            embedded_search_enabled: Some(true),
        });
        assert!(
            embedded
                .metadata
                .description
                .unwrap()
                .contains("`find`/Glob, `grep`/Grep, and Read")
        );
    }
}
