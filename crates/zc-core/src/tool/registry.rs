//! Port of `apps/zcode-cli/packages/core/src/tool/registry.ts`, the provider description of a
//! tool ([`tool_description_for_provider`]: the description, then its model instructions as a
//! `Usage:` list).
//!
//! Not ported yet: the registry itself (`ToolRegistry`, aliases, `toContracts`,
//! `createToolRegistry`): the chat screen keeps its tools in `polybius::chat_tools::ChatTools`
//! and builds the provider definitions there with this function.

use crate::tool::types::ToolMetadata;

/// The description the provider gets: `description`, then a blank line and `Usage:` with one
/// `- ` line per non-empty trimmed model instruction; only the usage when the description is
/// empty; the description alone without instructions.
pub fn tool_description_for_provider(metadata: &ToolMetadata) -> Option<String> {
    let instructions: Vec<&str> = metadata
        .model_instructions
        .iter()
        .flatten()
        .map(|line| line.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|line| !line.is_empty())
        .collect();
    if instructions.is_empty() {
        return metadata.description.clone();
    }
    let usage = std::iter::once("Usage:".to_string())
        .chain(
            instructions
                .iter()
                .map(|instruction| format!("- {instruction}")),
        )
        .collect::<Vec<_>>()
        .join("\n");
    Some(match metadata.description.as_deref() {
        Some(description) if !description.is_empty() => format!("{description}\n\n{usage}"),
        _ => usage,
    })
}
