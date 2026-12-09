//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/tool-part-persistence.ts` (81
//! lines): the pending tool part of a tool call and the projection of an empty tool name.
//!
//! The contracts' `ModelToolCall` has no `modelCallWrapper` field, so the original's spread of
//! `toolCall.modelCallWrapper` into the part metadata has nothing to read here (STATUS.md).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_store_port::{
    MessagePart, ToolPart, ToolPartType, ToolState, ToolStatePending,
};
use zc_contracts::interfaces::shared::{MessageId, PartId};
use zc_contracts::model::index::ToolCall;
use zc_contracts::model::model::Model;
use zc_contracts::tools::tool_result_metadata::CompletedToolPartMetadata;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::model_tool_call_validation::{
    ModelToolCallValidationContext, ModelToolCallValidationModel, require_runtime_tool_call_name,
};
use crate::runtime::methods::message_persistence::persist_part;
use crate::runtime::types::RuntimeError;

/// `EMPTY_TOOL_NAME_PLACEHOLDER`.
const EMPTY_TOOL_NAME_PLACEHOLDER: &str = "empty_tool_name";
/// `PROVIDER_TOOL_NAME_METADATA_KEY`.
const PROVIDER_TOOL_NAME_METADATA_KEY: &str = "providerToolName";

/// `NonEmptyToolNameProjection`.
#[derive(Debug, Clone, PartialEq)]
pub struct NonEmptyToolNameProjection {
    /// `metadata`.
    pub metadata: Option<Map<String, Value>>,
    /// `toolName`.
    pub tool_name: String,
}

/// `toolName.trim().length > 0`: JavaScript's `trim` strips Unicode white space, line
/// terminators and U+FEFF.
fn js_trim_is_empty(value: &str) -> bool {
    value.chars().all(|c| c.is_whitespace() || c == '\u{feff}')
}

/// `projectToolNameForNonEmptyBoundary(toolName)`.
pub fn project_tool_name_for_non_empty_boundary(tool_name: &str) -> NonEmptyToolNameProjection {
    if !js_trim_is_empty(tool_name) {
        return NonEmptyToolNameProjection {
            metadata: None,
            tool_name: tool_name.to_string(),
        };
    }
    let mut metadata = Map::new();
    metadata.insert(
        PROVIDER_TOOL_NAME_METADATA_KEY.to_string(),
        json!(tool_name),
    );
    NonEmptyToolNameProjection {
        metadata: Some(metadata),
        tool_name: EMPTY_TOOL_NAME_PLACEHOLDER.to_string(),
    }
}

/// The options of [`persist_pending_tool_part`].
pub struct PersistPendingToolPartOptions<'a> {
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `declarationIndex`.
    pub declaration_index: i64,
    /// `input`.
    pub input: Map<String, Value>,
    /// `partID`.
    pub part_id: PartId,
    /// `toolCall`.
    pub tool_call: &'a ToolCall,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `metadata`.
    pub metadata: Option<CompletedToolPartMetadata>,
    /// `model`.
    pub model: Arc<dyn Model>,
}

/// `persistPendingToolPart(runtime, options)`.
pub fn persist_pending_tool_part(
    runtime: &AgentRuntime,
    options: PersistPendingToolPartOptions<'_>,
) -> Result<(), RuntimeError> {
    let (session_id, logger) = {
        let internal = runtime.lock();
        (internal.session_id.clone(), internal.logger.clone())
    };
    let projected = if js_trim_is_empty(&options.tool_call.name) {
        project_tool_name_for_non_empty_boundary(&options.tool_call.name)
    } else {
        let provider_id = options.model.provider_id().to_string();
        let model_id = options.model.model_id().to_string();
        let tool_name = require_runtime_tool_call_name(
            &options.tool_call.id,
            &options.tool_call.name,
            &ModelToolCallValidationContext {
                logger: logger.as_deref(),
                model: ModelToolCallValidationModel {
                    provider_id: &provider_id,
                    model_id: &model_id,
                },
                source: "persistPendingToolPart",
                trace_context: &options.trace_context,
            },
        )
        .map_err(|error| RuntimeError::from(*error))?;
        NonEmptyToolNameProjection {
            metadata: None,
            tool_name,
        }
    };
    let mut metadata = projected.metadata.clone().unwrap_or_default();
    if let Some(Value::Object(extra)) = options
        .metadata
        .as_ref()
        .and_then(|metadata| serde_json::to_value(metadata).ok())
    {
        metadata.extend(extra);
    }
    let raw = serde_json::to_string(&json!({
        "tool": projected.tool_name,
        "input": options.tool_call.input,
    }))
    .unwrap_or_default();
    persist_part(
        runtime,
        &MessagePart::Tool(ToolPart {
            id: options.part_id,
            session_id,
            message_id: options.assistant_message_id,
            type_: ToolPartType::Value,
            call_id: options.tool_call.id.clone(),
            declaration_index: Some(options.declaration_index),
            tool: projected.tool_name,
            metadata: Some(metadata),
            state: ToolState::Pending(ToolStatePending {
                input: options.input,
                raw,
            }),
            extra: Map::new(),
        }),
        &options.trace_context,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values pinned by `lanes/t10/tool_part_persistence_probe.ts`.
    #[test]
    fn project_tool_name_for_non_empty_boundary_matches_the_original() {
        let cases = [
            ("Read", json!({"toolName": "Read"})),
            (
                "",
                json!({"metadata": {"providerToolName": ""}, "toolName": "empty_tool_name"}),
            ),
            (
                " \t\n",
                json!({"metadata": {"providerToolName": " \t\n"}, "toolName": "empty_tool_name"}),
            ),
            (
                "\u{feff}\u{00a0}",
                json!({"metadata": {"providerToolName": "\u{feff}\u{00a0}"},
                    "toolName": "empty_tool_name"}),
            ),
            (" x ", json!({"toolName": " x "})),
        ];
        for (name, expected) in cases {
            let projection = project_tool_name_for_non_empty_boundary(name);
            let mut actual = Map::new();
            if let Some(metadata) = projection.metadata {
                actual.insert("metadata".to_string(), Value::Object(metadata));
            }
            actual.insert("toolName".to_string(), json!(projection.tool_name));
            assert_eq!(Value::Object(actual), expected, "{name:?}");
        }
    }
}
