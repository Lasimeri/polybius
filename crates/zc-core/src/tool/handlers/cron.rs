//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/cron.ts` (390 lines): the four
//! automation tools CronCreate, CronList, CronUpdate and CronDelete over `automationPort`.
//!
//! Differences:
//! - A failed input `parse` is a `tool_execution_failed` `CoreError` with the schema error's
//!   message. A failed port call is the port's thrown `Error` carried as a foreign thrown value
//!   (`foreign_thrown_tool_error`): the executor's result has its name as `type` and its
//!   message, as the original's; the original's JavaScript `stack` cannot exist and is left out.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::automation_port::AutomationCreateContext;
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::tools::automation::{
    CronAutomation, CronCreateInput, CronCreateOutput, CronDeleteInput, CronDeleteOutput,
    CronListOutput, CronUpdateInput, CronUpdateOutput, cron_create_input_json_schema,
    cron_create_input_schema, cron_create_output_json_schema, cron_create_output_schema,
    cron_delete_input_json_schema, cron_delete_input_schema, cron_delete_output_json_schema,
    cron_delete_output_schema, cron_list_input_json_schema, cron_list_input_schema,
    cron_list_output_json_schema, cron_list_output_schema, cron_update_input_json_schema,
    cron_update_input_schema, cron_update_output_json_schema, cron_update_output_schema,
};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolHandler, ToolMetadata};

const CRON_TOOL_TIMEOUT_MS: i64 = 30_000;
const CRON_MODEL_BYTES: i64 = 32_000;

/// A rejected port call: the thrown `Error` itself, as a foreign thrown value, so the executor's
/// result has its `name` as `type` and its message (lanes/t7/port_error_probe.ts; no `stack`).
fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
        PortError::Failed { name, message } => crate::tool::types::foreign_thrown_tool_error(
            crate::runtime::types::RuntimeError::named(name, message),
        ),
    }
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

fn call_context(context: &ToolExecutionContext, tool_name: &str) -> Map<String, Value> {
    let mut details = Map::new();
    details.insert(
        "toolCallId".to_string(),
        Value::String(context.tool_call_id.clone()),
    );
    details.insert("toolName".to_string(), Value::String(tool_name.to_string()));
    details
}

/// `assertNotAutomationTurn`: the provider tool denylist only hides the write tools; the
/// handler refuses them in an automation turn by the executor's fact, before the port.
fn assert_not_automation_turn(
    context: &ToolExecutionContext,
    tool_name: &str,
) -> Result<(), ToolError> {
    if context.automation_turn != Some(true) {
        return Ok(());
    }
    Err(Box::new(create_core_error(
        CoreErrorType::PermissionDenied,
        &format!("{tool_name} is not allowed while running a scheduled automation."),
        Some(CreateCoreErrorOptions {
            cause: None,
            context: Some(call_context(context, tool_name)),
            recoverable: Some(false),
            retryable: Some(false),
        }),
    )))
}

/// `assertAutomationPort`: the port, or a `configuration_error`.
fn assert_automation_port<'a>(
    context: &'a ToolExecutionContext,
    tool_name: &str,
) -> Result<&'a Arc<dyn AutomationPort>, ToolError> {
    if let Some(port) = context.automation_port.as_ref() {
        return Ok(port);
    }
    Err(Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        &format!("AutomationPort is not configured for {tool_name}"),
        Some(CreateCoreErrorOptions {
            cause: None,
            context: Some(call_context(context, tool_name)),
            recoverable: Some(false),
            retryable: None,
        }),
    )))
}

/// `toModelAutomation`: the fields the model sees (`modelSelection` and `mode` are left out;
/// `scheduleRule` is kept, or an interval would show as its compatible cron only).
fn to_model_automation(automation: &CronAutomation) -> CronAutomation {
    CronAutomation {
        automation_id: automation.automation_id.clone(),
        title: automation.title.clone(),
        cron_expr: automation.cron_expr.clone(),
        prompt: automation.prompt.clone(),
        enabled: automation.enabled,
        lifecycle_status: automation.lifecycle_status,
        next_run_at: automation.next_run_at,
        last_run_at: automation.last_run_at,
        run_count: automation.run_count,
        recurring: automation.recurring,
        max_runs: automation.max_runs,
        model_selection: None,
        mode: None,
        schedule_rule: automation.schedule_rule.clone(),
    }
}

fn parse_as<T: serde::de::DeserializeOwned>(
    schema: zc_schema::Schema,
    input: &Value,
) -> Result<T, ToolError> {
    let parsed =
        zc_schema::zod3::parse(&schema, input).map_err(|error| failed(&error.to_string()))?;
    serde_json::from_value(parsed).map_err(|error| failed(&error.to_string()))
}

fn to_json<T: serde::Serialize>(output: &T) -> Result<Value, ToolError> {
    serde_json::to_value(output).map_err(|error| failed(&error.to_string()))
}

/// `${context.model.providerId}/${context.model.modelId}`: the session model a session cron
/// runs on, taken from the runtime and never from the model-controlled input.
/// `None` without a session model (no `context.model`, or a model port that wraps none).
fn session_model_reference(context: &ToolExecutionContext) -> Option<String> {
    let model = context.model.as_ref()?.model()?;
    Some(format!("{}/{}", model.provider_id(), model.model_id()))
}

/// `cronCreateHandler`.
pub fn cron_create_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    assert_not_automation_turn(context, "CronCreate")?;
    let parsed: CronCreateInput = parse_as(cron_create_input_schema(), input)?;
    let port = assert_automation_port(context, "CronCreate")?;

    let automation = port
        .create(
            &parsed,
            Some(&AutomationCreateContext {
                model: session_model_reference(context),
                // A cron created in a session reuses that session on every later fire.
                session_id: Some(context.session_id.clone()),
            }),
        )
        .map_err(port_failure)?;
    to_json(&CronCreateOutput {
        automation: to_model_automation(&automation),
        message: format!("Created automation {}.", automation.automation_id),
    })
}

/// `cronListHandler`.
pub fn cron_list_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    zc_schema::zod3::parse(&cron_list_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;
    let port = assert_automation_port(context, "CronList")?;

    let automations = port.list().map_err(port_failure)?;
    to_json(&CronListOutput {
        automations: automations.iter().map(to_model_automation).collect(),
    })
}

/// `cronUpdateHandler`.
pub fn cron_update_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    assert_not_automation_turn(context, "CronUpdate")?;
    let parsed: CronUpdateInput = parse_as(cron_update_input_schema(), input)?;
    let port = assert_automation_port(context, "CronUpdate")?;

    let automation = port.update(&parsed).map_err(port_failure)?;
    to_json(&CronUpdateOutput {
        automation: to_model_automation(&automation),
        message: format!("Updated automation {}.", automation.automation_id),
    })
}

/// `cronDeleteHandler`.
pub fn cron_delete_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    assert_not_automation_turn(context, "CronDelete")?;
    let parsed: CronDeleteInput = parse_as(cron_delete_input_schema(), input)?;
    let port = assert_automation_port(context, "CronDelete")?;

    let deleted = port.delete(&parsed).map_err(port_failure)?;
    let message = if deleted {
        format!("Deleted automation {}.", parsed.id)
    } else {
        format!(
            "Automation {} was not found in the current workspace.",
            parsed.id
        )
    };
    to_json(&CronDeleteOutput {
        deleted,
        id: parsed.id,
        message,
    })
}

/// `cronPermission(permission, reason, needsApproval)`.
fn cron_permission(permission: &str, reason: &str, needs_approval: bool) -> ToolPermissionSpec {
    ToolPermissionSpec {
        permission: permission.to_string(),
        reason: reason.to_string(),
        risk_level: RiskLevel::Medium,
        side_effect_scope: ToolSideEffectScope::Workspace,
        needs_approval,
        pattern_sources: vec![
            ToolPermissionPatternSource::ToolName,
            ToolPermissionPatternSource::Input,
        ],
        always_allow_pattern_sources: if needs_approval {
            None
        } else {
            Some(vec![ToolPermissionPatternSource::ToolName])
        },
        deny_priority: ToolDenyPriority::BeforeAsk,
        always_ask: None,
        ask_options: None,
    }
}

/// `cronResultBudget`.
fn cron_result_budget() -> ToolResultBudget {
    ToolResultBudget {
        max_inline_bytes: CRON_MODEL_BYTES,
        max_model_bytes: CRON_MODEL_BYTES,
        strategy: ToolResultBudgetStrategy::Truncate,
        preview: Some(ToolResultBudgetPreview {
            max_bytes: Some(CRON_MODEL_BYTES),
            max_lines: None,
            direction: Some(ToolResultPreviewDirection::Head),
        }),
        artifact: None,
    }
}

/// `cronTimeout`.
fn cron_timeout() -> ToolTimeoutPolicy {
    ToolTimeoutPolicy::Timed {
        explicit_kind: true,
        policy: TimedToolTimeoutPolicy {
            default_ms: CRON_TOOL_TIMEOUT_MS,
            max_ms: Some(CRON_TOOL_TIMEOUT_MS),
            allow_call_override: false,
            cleanup_grace_ms: None,
        },
    }
}

fn cron_cancellation(message: &str) -> ToolCancellationPolicy {
    ToolCancellationPolicy {
        supported: true,
        cleanup: ToolCancellationCleanup::None,
        user_visible_message: message.to_string(),
    }
}

fn cron_trace(propagate_to_adapters: bool) -> ToolTracePolicy {
    ToolTracePolicy {
        required: True,
        propagate_to_adapters,
        record_input: ToolTraceRecording::Summary,
        record_output: ToolTraceRecording::Summary,
    }
}

/// The parts in which the four entries differ.
struct CronEntryParts {
    capability: &'static str,
    name: &'static str,
    search_hint: Option<&'static str>,
    description: &'static str,
    model_instructions: Option<&'static [&'static str]>,
    read_only: bool,
    destructive: bool,
    concurrent_safe: bool,
    side_effect_scope: ToolSideEffectScope,
    risk_level: RiskLevel,
    needs_approval: bool,
    handler: ToolHandler,
    input_json: zc_contracts::model::index::JsonSchema,
    output_json: zc_contracts::model::index::JsonSchema,
    runtime_input: zc_schema::Schema,
    runtime_output: zc_schema::Schema,
    permission: ToolPermissionSpec,
    cancellation_message: &'static str,
    propagate_to_adapters: bool,
}

fn cron_entry(parts: CronEntryParts) -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: parts.capability.to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: parts.input_json,
            output_schema: parts.output_json,
            strict: None,
            requires_user_interaction: None,
            permission: parts.permission,
            result_budget: cron_result_budget(),
            timeout: cron_timeout(),
            cancellation: cron_cancellation(parts.cancellation_message),
            trace: cron_trace(parts.propagate_to_adapters),
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: parts.search_hint.map(str::to_string),
            name: parts.name.to_string(),
            description: Some(parts.description.to_string()),
            model_instructions: parts
                .model_instructions
                .map(|lines| lines.iter().map(|line| line.to_string()).collect()),
            allowed_in_plan_mode: None,
            read_only: parts.read_only,
            destructive: parts.destructive,
            concurrent_safe: parts.concurrent_safe,
            requires_user_interaction: None,
            timeout_ms: Some(CRON_TOOL_TIMEOUT_MS),
            max_output_bytes: Some(CRON_MODEL_BYTES),
            side_effect_scope: parts.side_effect_scope,
            risk_level: parts.risk_level,
            needs_approval: parts.needs_approval,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: parts.handler,
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(parts.runtime_input),
        runtime_output_schema: Some(parts.runtime_output),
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

/// CronCreate's `modelInstructions`. A second-order schedule is constrained here in the
/// contract; the automation turn's mutation denylist is the permission boundary.
const CRON_CREATE_MODEL_INSTRUCTIONS: [&str; 13] = [
    "Use this only when the user explicitly asks to schedule future automatic work.",
    "Interpret cron in the user's local timezone using fields: minute hour day-of-month month day-of-week. Do not convert to UTC.",
    // Any "N from now" phrase takes delayMinutes: a self-computed one-shot time that has just
    // passed would silently roll a full year forward.
    "For any schedule expressed as a delay from now \u{2014} 'in 3 minutes' sets delayMinutes=3, '8\u{5206}\u{949f}\u{540e}' sets delayMinutes=8, 'in 2 hours' sets delayMinutes=120, 'later'/'\u{7a0d}\u{540e}' \u{2014} set delayMinutes to the total whole minutes, omit cron, set recurring=false, and omit maxRuns. The host anchors to its real current clock; never infer the current time or convert a relative delay into a cron or clock time yourself.",
    "Use '*/20 * * * *' for every 20 minutes, '0 * * * *' for hourly, and '0 9 * * 1-5' for weekdays at 09:00.",
    // Every N units always takes the carrier and scheduleRule, anchored at the save time.
    "For every N minutes/hours/days/weeks/months/years, always set intervalUnit (minute|hourly|daily|weekly|monthly|yearly) and interval together. interval must be an integer from 1 to 200, including values cron could express directly. Supply a legal 5-field compatible cron only for time-of-day/day/weekday/month slots; never put an out-of-range step in cron. Examples: every 20 minutes -> intervalUnit='minute', interval=20, cron='* * * * *'; every 31 hours at minute 49 -> intervalUnit='hourly', interval=31, cron='49 * * * *'; every 40 days at 09:00 -> intervalUnit='daily', interval=40, cron='0 9 * * *'. Omit intervalUnit/interval only for ordinary calendar cron schedules, such as weekdays at 09:00.",
    "Pin minute, hour, day-of-month, and month in cron only for an absolute wall-clock date the user names outright, such as 'tomorrow at 9am' or 'on July 30 at 20:00'; set recurring=false and omit maxRuns (the default limit is 1). A relative one-shot such as '8\u{5206}\u{949f}\u{540e}' or 'in 2 hours' must use delayMinutes instead, because a self-computed one-shot time that has just passed silently rolls a full year forward.",
    "For exactly N scheduled runs, set recurring=false and maxRuns=N. recurring=true is indefinite and must not be combined with maxRuns.",
    "Automations persist in the current workspace until the user deletes them. Finite automations become completed and retain their history; they are not session-only or auto-deleted.",
    "Honor exact user-provided times without adding jitter or shifting the schedule.",
    "Do not include workspace paths or identities in the input; the current session workspace is used.",
    "Always set title and preserve the user's natural-language schedule phrase verbatim in it. The title may be concise, but must not omit timing such as '\u{6bcf}20\u{5206}\u{949f}', '\u{6bcf}\u{5929}\u{65e9}\u{4e0a}9\u{70b9}', or 'every Friday'.",
    "Write prompt as a complete instruction that can run later without relying on unstated conversation context.",
    "Write the final work directly in prompt. Never ask the scheduled run to create, schedule, or configure another automation, and never ask it to call CronCreate.",
];

/// `cronCreateToolEntry`.
pub fn cron_create_tool_entry() -> ToolEntry {
    cron_entry(CronEntryParts {
        capability: "Create a scheduled automation for the current workspace",
        name: "CronCreate",
        search_hint: Some("schedule a recurring or one-shot prompt"),
        description: "Create a persistent scheduled automation in the current workspace. It uses the host's real current clock for relative delayMinutes schedules, or a standard 5-field cron expression in the user's local timezone for absolute/recurring schedules, and survives app restarts. The prompt must describe the final scheduled work directly and must never ask the run to create, schedule, or configure another automation or call CronCreate.",
        model_instructions: Some(&CRON_CREATE_MODEL_INSTRUCTIONS),
        read_only: false,
        destructive: false,
        concurrent_safe: false,
        side_effect_scope: ToolSideEffectScope::Workspace,
        risk_level: RiskLevel::Medium,
        needs_approval: true,
        handler: Arc::new(cron_create_handler),
        input_json: cron_create_input_json_schema(),
        output_json: cron_create_output_json_schema(),
        runtime_input: cron_create_input_schema(),
        runtime_output: cron_create_output_schema(),
        permission: cron_permission(
            "automation.create",
            "CronCreate creates a scheduled background automation for this workspace",
            true,
        ),
        cancellation_message: "CronCreate was cancelled before the automation was created",
        propagate_to_adapters: true,
    })
}

/// `cronListToolEntry`.
pub fn cron_list_tool_entry() -> ToolEntry {
    cron_entry(CronEntryParts {
        capability: "List scheduled automations for the current workspace",
        name: "CronList",
        search_hint: Some("list active cron jobs"),
        description: "List scheduled automations in the current workspace.",
        model_instructions: None,
        read_only: true,
        destructive: false,
        concurrent_safe: true,
        side_effect_scope: ToolSideEffectScope::None,
        risk_level: RiskLevel::Low,
        needs_approval: false,
        handler: Arc::new(cron_list_handler),
        input_json: cron_list_input_json_schema(),
        output_json: cron_list_output_json_schema(),
        runtime_input: cron_list_input_schema(),
        runtime_output: cron_list_output_schema(),
        permission: ToolPermissionSpec {
            permission: "automation.read".to_string(),
            reason: "CronList only reads scheduled automations for this workspace".to_string(),
            risk_level: RiskLevel::Low,
            side_effect_scope: ToolSideEffectScope::None,
            needs_approval: false,
            pattern_sources: vec![ToolPermissionPatternSource::ToolName],
            always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
            deny_priority: ToolDenyPriority::BeforeAsk,
            always_ask: None,
            ask_options: None,
        },
        cancellation_message: "CronList was cancelled before automations were returned",
        propagate_to_adapters: false,
    })
}

/// CronUpdate's `modelInstructions`.
const CRON_UPDATE_MODEL_INSTRUCTIONS: [&str; 9] = [
    "Use CronList first when the automation id is not already known. Never guess an automation id.",
    "Always pass title on every CronUpdate. Rewrite it so it describes the task after the update and keeps the user's natural-language schedule phrase consistent with cron; for example, changing every 5 minutes to every 6 minutes must also update the title.",
    "Apart from the required synchronized title, only pass fields the user asked to change. Omitted fields preserve their existing values.",
    "Interpret cron in the user's local timezone using five fields: minute hour day-of-month month day-of-week. Do not convert to UTC.",
    // An N-unit update takes the carrier too, or a short interval becomes a wall-clock cron and
    // a long one an illegal cron.
    "To create or change every N minutes/hours/days/weeks/months/years, pass intervalUnit and interval together for every N-unit schedule. interval must be an integer from 1 to 200 even when cron could express N. Also pass a legal compatible cron with only the time/day/weekday/month slot; for example, every 40 days at 09:00 uses intervalUnit='daily', interval=40, cron='0 9 * * *'. Omit the pair only when preserving or using an ordinary calendar cron schedule.",
    "Use numeric maxRuns only with recurring=false. Setting recurring=true clears any old finite limit automatically; never combine recurring=true with a numeric maxRuns.",
    "CronUpdate cannot change workspace, session binding, model, provider, mode, thought level, run count, history, or enabled state.",
    "Do not simulate an update by deleting and recreating the automation.",
    "After a successful update, reply with only a brief confirmation. Do not restate the automation fields in a fenced code block or simulate a text file because the UI renders the updated automation card.",
];

/// `cronUpdateToolEntry`.
pub fn cron_update_tool_entry() -> ToolEntry {
    cron_entry(CronEntryParts {
        capability: "Update a scheduled automation in the current workspace",
        name: "CronUpdate",
        search_hint: None,
        description: "Update selected definition fields of an existing scheduled automation in the current workspace while preserving its id and run history.",
        model_instructions: Some(&CRON_UPDATE_MODEL_INSTRUCTIONS),
        read_only: false,
        destructive: false,
        concurrent_safe: false,
        side_effect_scope: ToolSideEffectScope::Workspace,
        risk_level: RiskLevel::Medium,
        needs_approval: true,
        handler: Arc::new(cron_update_handler),
        input_json: cron_update_input_json_schema(),
        output_json: cron_update_output_json_schema(),
        runtime_input: cron_update_input_schema(),
        runtime_output: cron_update_output_schema(),
        permission: cron_permission(
            "automation.update",
            "CronUpdate changes a scheduled background automation in this workspace",
            true,
        ),
        cancellation_message: "CronUpdate was cancelled before the automation was updated",
        propagate_to_adapters: true,
    })
}

/// `cronDeleteToolEntry`.
pub fn cron_delete_tool_entry() -> ToolEntry {
    cron_entry(CronEntryParts {
        capability: "Delete a scheduled automation from the current workspace",
        name: "CronDelete",
        search_hint: Some("cancel a scheduled cron job"),
        description: "Delete a scheduled automation from the current workspace by automation id.",
        model_instructions: None,
        read_only: false,
        destructive: true,
        concurrent_safe: false,
        side_effect_scope: ToolSideEffectScope::Workspace,
        risk_level: RiskLevel::Medium,
        needs_approval: true,
        handler: Arc::new(cron_delete_handler),
        input_json: cron_delete_input_json_schema(),
        output_json: cron_delete_output_json_schema(),
        runtime_input: cron_delete_input_schema(),
        runtime_output: cron_delete_output_schema(),
        permission: cron_permission(
            "automation.delete",
            "CronDelete removes a scheduled background automation from this workspace",
            true,
        ),
        cancellation_message: "CronDelete was cancelled before the automation was deleted",
        propagate_to_adapters: true,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::CancelToken;

    use super::*;

    /// The probe's fake port: one automation; records what `create` and `update` receive.
    #[derive(Default)]
    struct Port {
        seen: Mutex<Vec<Value>>,
    }

    fn automation() -> CronAutomation {
        serde_json::from_value(json!({
            "automationId": "a1", "title": "every 20 minutes", "cronExpr": "*/20 * * * *",
            "prompt": "check", "enabled": true, "lifecycleStatus": "active", "runCount": 0,
            "recurring": true, "modelSelection": { "providerId": "p", "modelId": "m" }
        }))
        .unwrap()
    }

    impl AutomationPort for Port {
        fn create(
            &self,
            input: &CronCreateInput,
            context: Option<&AutomationCreateContext>,
        ) -> Result<CronAutomation, PortError> {
            self.seen.lock().unwrap().push(json!([
                "create",
                serde_json::to_value(input).unwrap(),
                serde_json::to_value(context).unwrap()
            ]));
            Ok(automation())
        }
        fn update(&self, input: &CronUpdateInput) -> Result<CronAutomation, PortError> {
            self.seen
                .lock()
                .unwrap()
                .push(json!(["update", serde_json::to_value(input).unwrap()]));
            Ok(automation())
        }
        fn list(&self) -> Result<Vec<CronAutomation>, PortError> {
            Ok(vec![automation()])
        }
        fn delete(&self, input: &CronDeleteInput) -> Result<bool, PortError> {
            Ok(input.id == "a1")
        }
    }

    fn context(port: &Arc<Port>) -> ToolExecutionContext {
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.automation_port = Some(port.clone());
        context
    }

    fn error_json(error: &CoreError) -> Value {
        json!({
            "type": error.type_.as_str(), "code": error.code, "message": error.message,
            "context": error.context, "recoverable": error.recoverable,
            "retryable": error.retryable
        })
    }

    use zc_contracts::errors::index::CoreError;

    /// lanes/t7/cron_probe.ts, lines `create` to `noPort`.
    #[test]
    fn the_handlers_match_the_original() {
        let port = Arc::new(Port::default());
        let context = context(&port);
        let shown = json!({"automationId":"a1","title":"every 20 minutes","cronExpr":"*/20 * * * *","prompt":"check","enabled":true,"lifecycleStatus":"active","runCount":0,"recurring":true});
        let create_input = json!({ "title": "t", "cron": "*/20 * * * *", "prompt": "check" });
        assert_eq!(
            cron_create_handler(&create_input, &context).unwrap(),
            json!({ "automation": shown, "message": "Created automation a1." })
        );
        assert_eq!(
            cron_list_handler(&json!({}), &context).unwrap(),
            json!({ "automations": [shown] })
        );
        assert_eq!(
            cron_update_handler(&json!({ "id": "a1", "title": "t2" }), &context).unwrap(),
            json!({ "automation": shown, "message": "Updated automation a1." })
        );
        assert_eq!(
            cron_delete_handler(&json!({ "id": "a1" }), &context).unwrap(),
            json!({"deleted":true,"id":"a1","message":"Deleted automation a1."})
        );
        assert_eq!(
            cron_delete_handler(&json!({ "id": "zz" }), &context).unwrap(),
            json!({"deleted":false,"id":"zz","message":"Automation zz was not found in the current workspace."})
        );
        // The probe's `createModel` call: the session model `p`/`m` on `context.model`.
        let mut with_model = context.clone();
        with_model.model = Some(Arc::new(
            crate::tool::types::test_model::SessionModelPort::new("p", "m"),
        ));
        assert_eq!(
            cron_create_handler(&create_input, &with_model).unwrap(),
            json!({ "automation": shown, "message": "Created automation a1." })
        );
        let mut seen = port.seen.lock().unwrap().clone();
        // The probe calls createModel second, after create; the Rust test calls it last.
        let create_model = seen.pop().unwrap();
        seen.insert(1, create_model);
        assert_eq!(
            Value::Array(seen),
            json!([["create",{"cron":"*/20 * * * *","prompt":"check","title":"t"},{"sessionId":"s"}],["create",{"cron":"*/20 * * * *","prompt":"check","title":"t"},{"model":"p/m","sessionId":"s"}],["update",{"id":"a1","title":"t2"}]])
        );

        let mut turn = context;
        turn.automation_turn = Some(true);
        assert_eq!(
            error_json(&cron_create_handler(&json!({}), &turn).unwrap_err()),
            json!({"type":"permission_denied","code":"PERMISSION_DENIED","message":"CronCreate is not allowed while running a scheduled automation.","context":{"toolCallId":"c","toolName":"CronCreate"},"recoverable":false,"retryable":false})
        );
        let bare = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        assert_eq!(
            error_json(&cron_list_handler(&json!({}), &bare).unwrap_err()),
            json!({"type":"configuration_error","code":"CONFIGURATION_ERROR","message":"AutomationPort is not configured for CronList","context":{"toolCallId":"c","toolName":"CronList"},"recoverable":false,"retryable":false})
        );
    }

    /// lanes/t7/cron_probe.ts, lines `meta:*` and `perm:*` (the decisive fields).
    #[test]
    fn the_entries_match_the_original() {
        let create = cron_create_tool_entry();
        let instructions = create.metadata.model_instructions.clone().unwrap();
        assert_eq!(instructions.len(), 13);
        assert!(instructions[2].starts_with("For any schedule expressed as a delay from now \u{2014} 'in 3 minutes' sets delayMinutes=3, '8\u{5206}\u{949f}\u{540e}' sets"));
        assert!(instructions[10].contains("'\u{6bcf}20\u{5206}\u{949f}', '\u{6bcf}\u{5929}\u{65e9}\u{4e0a}9\u{70b9}', or 'every Friday'"));
        assert!(
            create
                .declaration
                .permission
                .always_allow_pattern_sources
                .is_none()
        );
        let update = cron_update_tool_entry();
        assert_eq!(update.metadata.model_instructions.unwrap().len(), 9);
        assert_eq!(update.metadata.search_hint, None);
        let list = cron_list_tool_entry();
        assert!(list.metadata.read_only && list.metadata.model_instructions.is_none());
        assert!(!list.declaration.trace.propagate_to_adapters);
        let delete = cron_delete_tool_entry();
        assert!(delete.metadata.destructive);
        assert_eq!(
            delete.declaration.permission.permission,
            "automation.delete"
        );
        assert_eq!(
            delete.metadata.search_hint.as_deref(),
            Some("cancel a scheduled cron job")
        );
    }
}
