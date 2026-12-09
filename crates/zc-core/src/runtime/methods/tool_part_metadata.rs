//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/tool-part-metadata.ts` (40 lines):
//! the metadata of a completed tool part.

use serde_json::Map;
use zc_contracts::tools::tool_result_metadata::{
    CompletedToolModelContent, CompletedToolPartMetadata, SchemaVersion1,
    ToolResultSerializationMetadata,
};
use zc_contracts::tools::tool_search::{
    PersistedToolSearchContentItem, persisted_tool_search_content_schema,
};

use crate::tool::types::ToolExecutionResult;

/// `mcpToolPartMetadata(presentation)`.
pub fn mcp_tool_part_metadata(
    presentation: Option<&crate::tool::types::ToolMetadataMcpPresentation>,
) -> Option<CompletedToolPartMetadata> {
    let display =
        crate::tool::executor::result_display::on_executor::create_mcp_tool_display(presentation)?;
    Some(CompletedToolPartMetadata {
        model_content: None,
        schema_version: SchemaVersion1,
        display: Some(display),
        serialization: None,
        extra: Map::new(),
    })
}

/// `PersistedToolSearchContentSchema.safeParse(result.modelContent)`: `None` when absent or
/// not a non-empty array of text / tool reference blocks.
fn parse_persisted_tool_search_content(
    model_content: Option<&zc_contracts::model::index::ModelMessageContent>,
) -> Option<CompletedToolModelContent> {
    let value = serde_json::to_value(model_content?).ok()?;
    let data = zc_schema::zod3::parse(&persisted_tool_search_content_schema(), &value).ok()?;
    let items: Vec<PersistedToolSearchContentItem> = serde_json::from_value(data).ok()?;
    Some(CompletedToolModelContent::Blocks(items))
}

/// `completedToolPartMetadata(result)`.
pub fn completed_tool_part_metadata(result: &ToolExecutionResult) -> CompletedToolPartMetadata {
    let model_content = parse_persisted_tool_search_content(result.model_content.as_ref());
    let serialization =
        result
            .serialization
            .as_ref()
            .map(|serialization| ToolResultSerializationMetadata {
                truncated: serialization.truncated,
                original_bytes: serialization.original_bytes as i64,
                returned_bytes: serialization.returned_bytes as i64,
                budget_strategy: serialization.budget_strategy,
                artifact_path: serialization
                    .artifact_path
                    .clone()
                    .filter(|path| !path.is_empty()),
            });
    let mut extra = Map::new();
    // Resume must restore the file snapshot the model really read; relying on the tool_result
    // text alone would bind the main path to the provider's display format, so new sessions
    // persist the read state structurally.
    if let Some(read_file_state) = &result.read_file_state_metadata {
        extra.insert("readFileState".to_string(), read_file_state.to_value());
    }
    CompletedToolPartMetadata {
        model_content,
        schema_version: SchemaVersion1,
        display: result.display.clone(),
        serialization,
        extra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use zc_contracts::model::index::ModelMessageContent;

    fn result(model_content: Option<ModelMessageContent>) -> ToolExecutionResult {
        ToolExecutionResult {
            tool_call_id: "c1".to_string(),
            tool_name: "t".to_string(),
            success: true,
            output: Value::Null,
            turn_control: None,
            follow_up_user_input: None,
            display: None,
            model_content,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
            error: None,
            duration_ms: 0,
            started_at: 0,
            completed_at: 0,
        }
    }

    /// Values pinned by `lanes/t10/tool_part_metadata_probe.ts`.
    #[test]
    fn completed_tool_part_metadata_matches_the_original() {
        let text = completed_tool_part_metadata(&result(Some(ModelMessageContent::Text(
            "plain".to_string(),
        ))));
        assert_eq!(
            serde_json::to_value(&text).unwrap(),
            json!({"schemaVersion": 1})
        );
        let blocks: ModelMessageContent = serde_json::from_value(json!([
            {"type": "text", "text": "x"},
            {"type": "tool_reference", "toolName": "Read"}
        ]))
        .unwrap();
        let parsed = completed_tool_part_metadata(&result(Some(blocks)));
        assert_eq!(
            serde_json::to_value(&parsed).unwrap(),
            json!({"schemaVersion": 1, "modelContent": [
                {"type": "text", "text": "x"},
                {"type": "tool_reference", "toolName": "Read"}
            ]})
        );
        let empty = completed_tool_part_metadata(&result(None));
        assert_eq!(
            serde_json::to_value(&empty).unwrap(),
            json!({"schemaVersion": 1})
        );
    }
}
