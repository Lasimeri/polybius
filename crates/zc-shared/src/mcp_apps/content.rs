//! Port of `packages/shared/src/mcp-apps/content.ts`: plain text of MCP Apps content blocks.

use serde_json::Value;

use super::host_contract::McpAppsContentBlock;

/// Joins the text of the `text` blocks with newlines; other blocks are skipped.
pub fn concat_mcp_apps_text_content(content: &[McpAppsContentBlock]) -> String {
    content
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn joins_text_blocks_only() {
        let blocks: Vec<McpAppsContentBlock> = serde_json::from_value(json!([
            {"type": "text", "text": "a"},
            {"type": "image", "data": "x"},
            {"type": "text", "text": 3},
            {"type": "text", "text": "b"}
        ]))
        .expect("blocks");
        assert_eq!(concat_mcp_apps_text_content(&blocks), "a\nb");
    }
}
