//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/deferred-tool-call.ts` (56 lines):
//! `deferredToolCallEntry`, the control entry through which the model calls one deferred tool.
//! The executor unwraps the call before scheduling (`tool/deferred_call.rs`), so the handler
//! is never reached by a resolved call.
//!
//! Difference: the handler's `throw new Error(..)` is a `tool_execution_failed` `CoreError`
//! with the same message (a handler error is a `ToolError`, `Box<CoreError>`, in the port).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::tools::contract::{
    NoToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy, ToolContractDeclaration,
    ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec, ToolResultBudget,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::deferred_tool_call::{
    DEFERRED_TOOL_CALL_NAME, deferred_tool_call_input_json_schema, deferred_tool_call_input_schema,
};
use zc_schema::unknown;

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_CONTROL_RESULT_BYTES: i64 = 100_000;

/// The handler: a deferred call must have been resolved before execution.
fn deferred_tool_call_handler(
    _input: &Value,
    _context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    Err(Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        "DeferredToolCall must be resolved before tool execution.",
        None::<CreateCoreErrorOptions>,
    )))
}

/// `deferredToolCallEntry`.
pub fn deferred_tool_call_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Call a deferred tool using its loaded definition".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: deferred_tool_call_input_json_schema(),
            output_schema: Map::new(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "tool.deferred_call".to_string(),
                reason: "Call a deferred tool".to_string(),
                risk_level: RiskLevel::High,
                side_effect_scope: ToolSideEffectScope::System,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_CONTROL_RESULT_BYTES,
                max_model_bytes: MAX_CONTROL_RESULT_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_CONTROL_RESULT_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "Tool call cancelled".to_string(),
            },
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
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: DEFERRED_TOOL_CALL_NAME.to_string(),
            description: Some(
                "Immediately call one deferred tool and return its result. Use ToolSearch to load its complete definition, then pass its exact name and input object. Only deferred tools can be called here; call resident tools directly using their normal tool calls."
                    .to_string(),
            ),
            model_instructions: None,
            allowed_in_plan_mode: None,
            // Unwrapped before scheduling and run with the target's properties: the control
            // entry itself declares neither read-only nor concurrency safety.
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: None,
            max_output_bytes: None,
            side_effect_scope: ToolSideEffectScope::System,
            risk_level: RiskLevel::High,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(deferred_tool_call_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(deferred_tool_call_input_schema()),
        runtime_output_schema: Some(unknown()),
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
