//! Port of `apps/zcode-cli/packages/core/src/mcp/app-tools.ts` (157 lines): MCP Apps
//! App-Provided Tools as core tool entries. An entry only describes how the model sees the
//! tool, how approval goes and how the result reaches the model; the call itself goes to the
//! executor the host injects (the instance mailbox of bootstrap: the pending call is delivered
//! to the renderer of the hosted page, which executes it and answers).
//!
//! Deviations, the same as the screen's MCP entries in `index.rs`:
//! - The handler does not run `normalizeMcpToolResultForModel` (image-normalization.ts holds
//!   only its two data helpers in the port): the result is passed on as its JSON value.
//! - The model formatter is the entry's budgeted text (`serialize_mcp_tool_result`), the
//!   formatter the screen's MCP entries use for `formatMcpToolResult`.
//! - The executor answers a `ToolError` where the original's promise rejects.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::interfaces::mcp_port::McpToolCallResult;
use zc_contracts::model::index::{JsonSchema, ModelMessageContent};
use zc_rt::CancelToken;
use zc_shared::mcp_apps::app_tools::{
    MCP_APPS_APP_TOOL_CALL_TIMEOUT_MS, MCP_APPS_APP_TOOL_CLAIM_TIMEOUT_MS,
};

use super::index::{mcp_tool_output_json_schema, serialize_mcp_tool_result};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolExecutionRetainer};

/// `MCP_APP_PROVIDED_TOOL_ENTRY_TIMEOUT_MS`: the claim deadline plus the execution deadline
/// plus a margin; the executor judges the two real deadlines by the canonical values.
pub const MCP_APP_PROVIDED_TOOL_ENTRY_TIMEOUT_MS: u64 =
    MCP_APPS_APP_TOOL_CLAIM_TIMEOUT_MS + MCP_APPS_APP_TOOL_CALL_TIMEOUT_MS + 5_000;

/// `McpAppProvidedToolDefinition`.
#[derive(Clone)]
pub struct McpAppProvidedToolDefinition {
    /// `retainExecution?`.
    pub retain_execution: Option<ToolExecutionRetainer>,
    /// `modelName`: the model-side name `app__<server>__<tool>`.
    pub model_name: String,
    /// `serverName`.
    pub server_name: String,
    /// `pluginId`: display and key only (the server name for a non-plugin server).
    pub plugin_id: String,
    /// `scopeId`: the page instance that exposes the tool (the newest initialized instance of
    /// the server): the sandbox scope.
    pub scope_id: String,
    /// `generation`.
    pub generation: i64,
    /// `toolName`: the tool's name inside the page.
    pub tool_name: String,
    /// `title?`.
    pub title: Option<String>,
    /// `description?`.
    pub description: Option<String>,
    /// `inputSchema`.
    pub input_schema: JsonSchema,
    /// `outputSchema?`.
    pub output_schema: Option<JsonSchema>,
    /// `readOnlyHint?`.
    pub read_only_hint: Option<bool>,
    /// `destructiveHint?`.
    pub destructive_hint: Option<bool>,
    /// `idempotentHint?`.
    pub idempotent_hint: Option<bool>,
}

/// The `call` argument of [`McpAppProvidedToolExecutor`].
pub struct McpAppProvidedToolCall<'a> {
    /// `definition`.
    pub definition: &'a McpAppProvidedToolDefinition,
    /// `arguments`.
    pub arguments: Map<String, Value>,
    /// `toolCallId`.
    pub tool_call_id: String,
}

/// `McpAppProvidedToolExecutor`: `options.signal` is the cancel token.
pub type McpAppProvidedToolExecutor = Arc<
    dyn Fn(McpAppProvidedToolCall<'_>, &CancelToken) -> Result<McpToolCallResult, ToolError>
        + Send
        + Sync,
>;

/// `createMcpAppProvidedToolEntry(definition, execute)`.
pub fn create_mcp_app_provided_tool_entry(
    definition: McpAppProvidedToolDefinition,
    execute: McpAppProvidedToolExecutor,
) -> ToolEntry {
    let read_only = definition.read_only_hint == Some(true);
    let destructive = definition.destructive_hint == Some(true);
    // Read-only runs without asking, the rest goes through the existing approval; the page is
    // untrusted sandbox code, so the risk is at least medium.
    let needs_approval = !read_only;
    let risk_level = if destructive {
        "high"
    } else if read_only {
        "low"
    } else {
        "medium"
    };
    let source = format!("the {} app page", definition.server_name);
    let description = [
        definition
            .title
            .clone()
            .filter(|title| title != &definition.tool_name),
        definition.description.clone(),
        Some(format!(
            "(Tool provided by {source}; available only while the app is open.)"
        )),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<String>>()
    .join("\n\n");

    let mut presentation = Map::new();
    presentation.insert(
        "serverName".into(),
        Value::from(definition.server_name.clone()),
    );
    presentation.insert("toolName".into(), Value::from(definition.tool_name.clone()));
    if let Some(text) = definition
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
    {
        presentation.insert("description".into(), Value::from(text.clone()));
    }
    presentation.insert("pluginId".into(), Value::from(definition.plugin_id.clone()));
    let metadata = json!({
        "concurrentSafe": read_only || definition.idempotent_hint == Some(true),
        "destructive": destructive,
        "description": description,
        "name": definition.model_name,
        "mcpPresentation": presentation,
        "needsApproval": needs_approval,
        "readOnly": read_only,
        "riskLevel": risk_level,
        "sideEffectScope": "network",
        "timeoutMs": MCP_APP_PROVIDED_TOOL_ENTRY_TIMEOUT_MS,
    });
    let declaration = json!({
        "capability": format!("App tool {} provided by {source}", definition.tool_name),
        "inputSchema": normalize_object_schema(&definition.input_schema),
        "outputSchema": mcp_tool_output_json_schema(),
        "permission": {
            "permission": "mcp",
            "reason": format!("App tool \"{}\" provided by {source}", definition.tool_name),
            "riskLevel": risk_level,
            "sideEffectScope": "network",
            "needsApproval": needs_approval,
            "patternSources": ["toolName", "input"],
            "denyPriority": "beforeAsk",
            // The model-side name is reused by other pages across sessions: "always allow"
            // holds only for this session and writes no persistent rule.
            "askOptions": {"allowAlways": "session"},
        },
        "resultBudget": {
            "maxInlineBytes": 100_000,
            "maxModelBytes": 50_000,
            "strategy": "truncate",
            "preview": {"direction": "head"},
        },
        "timeout": {
            "defaultMs": MCP_APP_PROVIDED_TOOL_ENTRY_TIMEOUT_MS,
            "allowCallOverride": false,
        },
        "cancellation": {
            "supported": true,
            "cleanup": "bestEffort",
            "userVisibleMessage": format!("App tool {} was cancelled", definition.model_name),
        },
        "trace": {
            "required": true,
            "propagateToAdapters": false,
            "recordInput": "summary",
            "recordOutput": "summary",
        },
    });
    let retain_execution = definition.retain_execution.clone();
    let handler_definition = definition;
    let handler = move |input: &Value, context: &ToolExecutionContext| {
        let arguments = match input {
            Value::Object(map) => map.clone(),
            _ => Map::new(),
        };
        let result = execute(
            McpAppProvidedToolCall {
                definition: &handler_definition,
                arguments,
                tool_call_id: context.tool_call_id.clone(),
            },
            &context.cancel,
        )?;
        serde_json::to_value(result).map_err(|error| {
            Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                &error.to_string(),
                None,
            ))
        })
    };
    ToolEntry {
        declaration: serde_json::from_value(declaration)
            .expect("the app tool declaration matches ToolContractDeclaration"),
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: serde_json::from_value(metadata)
            .expect("the app tool metadata matches ToolMetadata"),
        handler: Arc::new(handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(serialize_mcp_tool_result(output).content)
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: None,
        runtime_output_schema: None,
        retain_execution,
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

/// `normalizeObjectSchema`.
fn normalize_object_schema(schema: &JsonSchema) -> Value {
    let mut normalized = schema.clone();
    normalized.insert("type".into(), Value::from("object"));
    let properties = match schema.get("properties") {
        Some(Value::Object(properties)) => Value::Object(properties.clone()),
        _ => Value::Object(Map::new()),
    };
    normalized.insert("properties".into(), properties);
    Value::Object(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(
        extra: impl FnOnce(&mut McpAppProvidedToolDefinition),
    ) -> McpAppProvidedToolDefinition {
        let mut definition = McpAppProvidedToolDefinition {
            retain_execution: None,
            model_name: "app__srv__draw".to_string(),
            server_name: "srv".to_string(),
            plugin_id: "plug".to_string(),
            scope_id: "scope-1".to_string(),
            generation: 1,
            tool_name: "draw".to_string(),
            title: None,
            description: None,
            input_schema: serde_json::from_value(json!({"type": "object", "properties": []}))
                .expect("schema"),
            output_schema: None,
            read_only_hint: None,
            destructive_hint: None,
            idempotent_hint: None,
        };
        extra(&mut definition);
        definition
    }

    fn never() -> McpAppProvidedToolExecutor {
        Arc::new(|_, _| {
            Err(Box::new(create_core_error(
                CoreErrorType::ToolExecutionFailed,
                "never called",
                None,
            )))
        })
    }

    // Pinned by `lanes/t6/run6_app_tools_probe.ts` (run 2026-12-08).
    #[test]
    fn builds_the_entry_like_the_original() {
        let entry = create_mcp_app_provided_tool_entry(
            definition(|definition| {
                definition.title = Some("Draw".to_string());
                definition.description = Some("Draws.".to_string());
                definition.read_only_hint = Some(true);
            }),
            never(),
        );
        let metadata = serde_json::to_value(&entry.metadata).expect("metadata");
        assert_eq!(
            metadata["description"],
            json!(
                "Draw\n\nDraws.\n\n(Tool provided by the srv app page; available only while the app is open.)"
            )
        );
        assert_eq!(metadata["needsApproval"], json!(false));
        assert_eq!(metadata["riskLevel"], json!("low"));
        assert_eq!(metadata["concurrentSafe"], json!(true));
        assert_eq!(metadata["timeoutMs"], json!(40000));
        assert_eq!(
            metadata["mcpPresentation"],
            json!({"serverName": "srv", "toolName": "draw", "description": "Draws.", "pluginId": "plug"})
        );
        let declaration = serde_json::to_value(&entry.declaration).expect("declaration");
        assert_eq!(
            declaration["inputSchema"],
            json!({"type": "object", "properties": {}})
        );
        assert_eq!(
            declaration["capability"],
            json!("App tool draw provided by the srv app page")
        );

        let entry = create_mcp_app_provided_tool_entry(
            definition(|definition| {
                definition.title = Some("draw".to_string());
                definition.destructive_hint = Some(true);
            }),
            never(),
        );
        let metadata = serde_json::to_value(&entry.metadata).expect("metadata");
        assert_eq!(
            metadata["description"],
            json!("(Tool provided by the srv app page; available only while the app is open.)")
        );
        assert_eq!(metadata["needsApproval"], json!(true));
        assert_eq!(metadata["riskLevel"], json!("high"));
        assert_eq!(metadata["concurrentSafe"], json!(false));
    }
}
