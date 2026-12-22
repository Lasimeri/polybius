//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/tool-search.ts` (80 lines):
//! `toolSearchToolEntry`, the search over the current request's tool catalog.
//!
//! Differences: `context.abortSignal?.throwIfAborted()` is a `tool_cancelled` `CoreError` with
//! the message of the DOM `AbortError` ("This operation was aborted"); the handler's
//! `throw new Error(..)` and a failed `parse` are `tool_execution_failed` `CoreError`s with the
//! same message.

use std::sync::Arc;

use serde_json::{Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::{ModelMessageContent, ModelMessageContentBlock};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::tool_search::{
    ModelToolReferenceContentBlock, TOOL_SEARCH_NAME, tool_search_input_json_schema,
    tool_search_input_schema, tool_search_output_json_schema, tool_search_output_schema,
};

use crate::tool::search::description::NATIVE_TOOL_SEARCH_DESCRIPTION;
use crate::tool::search::search::search_tools;
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_SEARCH_RESULT_BYTES: i64 = 100_000;
const SEARCH_TIMEOUT_MS: i64 = 10_000;

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

/// The handler.
fn tool_search_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    if context.cancel.is_cancelled() {
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )));
    }
    let Some(tool_search) = context.tool_search.as_ref().filter(|search| search.enabled) else {
        return Err(failed("ToolSearch is not enabled for this request."));
    };
    let parsed = zc_schema::zod3::parse(&tool_search_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;
    let query = parsed
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let max_results = parsed
        .get("max_results")
        .and_then(Value::as_f64)
        .map(|value| value.max(0.0) as usize);
    let catalog = &tool_search.catalog;
    Ok(json!({
        "query": query,
        "matches": search_tools(&query, catalog, max_results),
        "total_deferred_tools": catalog.iter().filter(|tool| tool.deferred).count(),
    }))
}

/// `formatModelContent`.
pub fn format_tool_search_model_content(output: &Value) -> ModelMessageContent {
    let matches: Vec<String> = zc_schema::zod3::parse(&tool_search_output_schema(), output)
        .ok()
        .and_then(|parsed| parsed.get("matches").cloned())
        .and_then(|matches| serde_json::from_value(matches).ok())
        .unwrap_or_default();
    if matches.is_empty() {
        return ModelMessageContent::Text("No matching deferred tools found".to_string());
    }
    ModelMessageContent::Blocks(
        matches
            .into_iter()
            .map(|tool_name| {
                ModelMessageContentBlock::ToolReference(ModelToolReferenceContentBlock {
                    tool_name,
                })
            })
            .collect(),
    )
}

/// `toolSearchToolEntry`.
pub fn tool_search_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Search available tools and load their definitions".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: tool_search_input_json_schema(),
            output_schema: tool_search_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "tool.search".to_string(),
                reason: "Search the current allowed tool catalog".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_SEARCH_RESULT_BYTES,
                max_model_bytes: MAX_SEARCH_RESULT_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_SEARCH_RESULT_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: SEARCH_TIMEOUT_MS,
                    max_ms: Some(SEARCH_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "ToolSearch was cancelled".to_string(),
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
            name: TOOL_SEARCH_NAME.to_string(),
            // The model side uses a fixed text; the provider expands the schemas, the client
            // still returns only real references.
            description: Some(NATIVE_TOOL_SEARCH_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(SEARCH_TIMEOUT_MS),
            max_output_bytes: Some(MAX_SEARCH_RESULT_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(tool_search_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_tool_search_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(tool_search_input_schema()),
        runtime_output_schema: Some(tool_search_output_schema()),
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use zc_contracts::tools::tool_search::{
        ResolvedToolSearchMode, ToolSearchCandidate, ToolSearchExecutionContext,
    };
    use zc_rt::CancelToken;

    use super::*;

    fn candidate(name: &str, description: &str, deferred: bool) -> ToolSearchCandidate {
        ToolSearchCandidate {
            name: name.to_string(),
            aliases: None,
            mcp: None,
            description: Some(description.to_string()),
            search_hint: None,
            deferred,
        }
    }

    /// lanes/t7/websearch_probe.ts, lines `tsOff`, `tsSel`, `tsFmt`, `tsFmt0`.
    #[test]
    fn the_handler_and_the_model_content_match_the_original() {
        let entry = tool_search_tool_entry();
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        let error = (entry.handler)(&json!({ "query": "x" }), &context).unwrap_err();
        assert_eq!(error.message, "ToolSearch is not enabled for this request.");

        context.tool_search = Some(ToolSearchExecutionContext {
            mode: ResolvedToolSearchMode::Local,
            enabled: true,
            catalog: vec![
                candidate("Alpha", "alpha tool", true),
                candidate("Beta", "beta tool", true),
                candidate("Read", "read files", false),
            ],
            discovered: HashSet::new(),
        });
        let output = (entry.handler)(
            &json!({ "query": "select:Beta,Alpha", "max_results": 5 }),
            &context,
        )
        .unwrap();
        assert_eq!(
            output,
            json!({"query":"select:Beta,Alpha","matches":["Beta","Alpha"],"total_deferred_tools":2})
        );

        let format = entry.format_model_content.as_ref().unwrap();
        assert_eq!(
            serde_json::to_value(format(
                &json!({ "query": "q", "matches": ["Beta"], "total_deferred_tools": 2 })
            ))
            .unwrap(),
            json!([{ "type": "tool_reference", "toolName": "Beta" }])
        );
        assert_eq!(
            serde_json::to_value(format(
                &json!({ "query": "q", "matches": [], "total_deferred_tools": 2 })
            ))
            .unwrap(),
            json!("No matching deferred tools found")
        );
    }
}
