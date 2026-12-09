//! Port of `apps/zcode-cli/packages/core/src/tool/search/history.ts` (143 lines): the tools a
//! history discovered through ToolSearch (tool references, compaction boundaries) and the
//! projection of the tool references a request may carry.
//!
//! Differences from the original:
//! - `Pick<CompactBoundaryPayload, "boundaryId" | "preCompactDiscoveredTools">` is
//!   [`CompactDiscoveryMetadataInput`], built from a whole payload with `From`; the returned
//!   object is the runtime metadata's `RuntimeMessageCompactBoundary` (the same two fields).
//! - The `Set`s of [`ToolSearchHistory`] are `HashSet`s, as the contracts'
//!   `ToolSearchExecutionContext.discovered` is: a caller that lists them gets no insertion
//!   order.
//! - `projectToolReferences` takes `deferred` as an `Option` (the original's default is an empty
//!   set).

use std::collections::HashMap;
use std::collections::HashSet;

use zc_contracts::compact::index::CompactBoundaryPayload;
use zc_contracts::model::index::ModelToolContract;
use zc_contracts::model::index::{
    ModelMessageContent, ModelMessageContentBlock, ModelMessageRole, ModelTextContentBlock,
};
use zc_contracts::tools::tool_search::ResolvedToolSearchMode;

use crate::agent::message_history::{RuntimeMessageCompactBoundary, RuntimeMessageEntry};
use crate::tool::search::local_projection::{
    create_local_tool_definition_renderer, local_tools_already_loaded_reminder,
    local_tools_loaded_reminder,
};

/// The input of [`compact_discovery_metadata`]:
/// `Pick<CompactBoundaryPayload, "boundaryId" | "preCompactDiscoveredTools">`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactDiscoveryMetadataInput<'a> {
    /// `boundaryId`
    pub boundary_id: &'a str,
    /// `preCompactDiscoveredTools?`
    pub pre_compact_discovered_tools: Option<&'a [String]>,
}

impl<'a> From<&'a CompactBoundaryPayload> for CompactDiscoveryMetadataInput<'a> {
    fn from(boundary: &'a CompactBoundaryPayload) -> Self {
        CompactDiscoveryMetadataInput {
            boundary_id: &boundary.boundary_id,
            pre_compact_discovered_tools: boundary.pre_compact_discovered_tools.as_deref(),
        }
    }
}

/// `compactDiscoveryMetadata`: the discovery facts a compaction boundary keeps.
pub fn compact_discovery_metadata<'a>(
    boundary: impl Into<CompactDiscoveryMetadataInput<'a>>,
) -> RuntimeMessageCompactBoundary {
    let boundary = boundary.into();
    RuntimeMessageCompactBoundary {
        boundary_id: boundary.boundary_id.to_string(),
        pre_compact_discovered_tools: Some(
            boundary
                .pre_compact_discovered_tools
                .unwrap_or_default()
                .to_vec(),
        ),
    }
}

/// What [`collect_tool_search_history`] returns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolSearchHistory {
    /// `discovered`: every tool a successful tool result referenced, plus the compacted ones.
    pub discovered: HashSet<String>,
    /// `preCompactDiscoveredTools`: the tools the compaction boundaries carried.
    pub pre_compact_discovered_tools: HashSet<String>,
}

/// `collectToolSearchHistory`.
pub fn collect_tool_search_history(entries: &[RuntimeMessageEntry]) -> ToolSearchHistory {
    let mut discovered = HashSet::new();
    let mut pre_compact_discovered_tools = HashSet::new();
    for entry in entries {
        let metadata = match entry {
            RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
            RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
        };
        let compacted = metadata
            .and_then(|metadata| metadata.compact_boundary.as_ref())
            .and_then(|boundary| boundary.pre_compact_discovered_tools.as_deref())
            .unwrap_or_default();
        for name in compacted {
            discovered.insert(name.clone());
            pre_compact_discovered_tools.insert(name.clone());
        }
        let RuntimeMessageEntry::Message(entry) = entry else {
            continue;
        };
        if entry.message.role != ModelMessageRole::Tool || entry.message.is_error == Some(true) {
            continue;
        }
        let ModelMessageContent::Blocks(blocks) = &entry.message.content else {
            continue;
        };
        for block in blocks {
            if let ModelMessageContentBlock::ToolReference(block) = block {
                discovered.insert(block.tool_name.clone());
            }
        }
    }
    ToolSearchHistory {
        discovered,
        pre_compact_discovered_tools,
    }
}

/// `collectDiscoveredTools`.
pub fn collect_discovered_tools(entries: &[RuntimeMessageEntry]) -> HashSet<String> {
    collect_tool_search_history(entries).discovered
}

/// What `project_tool_references` returns.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedToolReferences {
    /// `entries`
    pub entries: Vec<RuntimeMessageEntry>,
    /// `loadedToolCallIds`
    pub loaded_tool_call_ids: HashSet<String>,
}

/// `projectToolReferences`: the history with every tool reference the request may not carry
/// removed (or, in Local mode, expanded into the tool's definition).
pub fn project_tool_references(
    entries: &[RuntimeMessageEntry],
    mode: ResolvedToolSearchMode,
    tools: &[ModelToolContract],
    deferred: Option<&HashSet<String>>,
) -> ProjectedToolReferences {
    let no_deferred = HashSet::new();
    let deferred = deferred.unwrap_or(&no_deferred);
    let catalog: Option<HashMap<&str, &ModelToolContract>> = (mode != ResolvedToolSearchMode::Off)
        .then(|| {
            tools
                .iter()
                .map(|tool| (tool.name.as_str(), tool))
                .collect()
        });
    let render_definition =
        (mode == ResolvedToolSearchMode::Local).then(create_local_tool_definition_renderer);
    // The results of one batch were not seen by the model yet: they join the delivered set only
    // at the next assistant message, so that parallel searches do not deduplicate each other.
    let mut visible: Option<HashSet<String>> =
        (mode == ResolvedToolSearchMode::Local).then(HashSet::new);
    let mut pending: Option<HashSet<String>> =
        (mode == ResolvedToolSearchMode::Local).then(HashSet::new);
    let mut projected: Vec<RuntimeMessageEntry> = Vec::new();
    let mut loaded_tool_call_ids: HashSet<String> = HashSet::new();
    for entry in entries {
        if let (Some(pending), Some(visible), RuntimeMessageEntry::Message(message)) =
            (pending.as_mut(), visible.as_mut(), entry)
            && message.message.role == ModelMessageRole::Assistant
        {
            visible.extend(pending.drain());
        }
        let metadata = match entry {
            RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
            RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
        };
        if mode == ResolvedToolSearchMode::Off
            && metadata.is_some_and(|metadata| metadata.tool_search_announcement.is_some())
        {
            continue;
        }
        let RuntimeMessageEntry::Message(message_entry) = entry else {
            projected.push(entry.clone());
            continue;
        };
        let ModelMessageContent::Blocks(original) = &message_entry.message.content else {
            projected.push(entry.clone());
            continue;
        };
        if message_entry.message.role != ModelMessageRole::Tool {
            projected.push(entry.clone());
            continue;
        }
        let mut content: Option<Vec<ModelMessageContentBlock>> = None;
        let mut definitions: Option<Vec<String>> = None;
        let mut already_loaded: Option<Vec<String>> = None;
        let mut newly_loaded: Option<Vec<String>> = None;
        let successful_search = message_entry.message.tool_name.as_deref() == Some("ToolSearch")
            && message_entry.message.is_error != Some(true);
        for (index, block) in original.iter().enumerate() {
            let ModelMessageContentBlock::ToolReference(reference) = block else {
                if let (Some(content), Some(list)) = (content.as_mut(), definitions.take()) {
                    content.push(local_definitions_block(&list));
                }
                if let Some(content) = content.as_mut() {
                    content.push(block.clone());
                }
                continue;
            };
            let tool = catalog
                .as_ref()
                .and_then(|catalog| catalog.get(reference.tool_name.as_str()).copied());
            if let Some(_tool) = tool.filter(|_| render_definition.is_none()) {
                // The success hint outside the result is Native only; Local gives its loading
                // and calling guidance inside the result.
                if successful_search
                    && let Some(tool_call_id) = message_entry
                        .message
                        .tool_call_id
                        .as_deref()
                        .filter(|id| !id.is_empty())
                {
                    loaded_tool_call_ids.insert(tool_call_id.to_string());
                }
                if let Some(content) = content.as_mut() {
                    content.push(block.clone());
                }
                continue;
            }
            // Copy only when a reference is really removed or expanded: ordinary results and
            // valid Native references share the original history.
            let content = content.get_or_insert_with(|| original[..index].to_vec());
            if let (Some(tool), Some(render_definition)) = (tool, render_definition.as_ref()) {
                let is_visible = visible
                    .as_ref()
                    .is_some_and(|visible| visible.contains(&tool.name));
                if successful_search && deferred.contains(&tool.name) && is_visible {
                    let list = already_loaded.get_or_insert_with(Vec::new);
                    if !list.contains(&tool.name) {
                        list.push(tool.name.clone());
                    }
                } else {
                    definitions
                        .get_or_insert_with(Vec::new)
                        .push(render_definition(tool));
                    // Resident and compaction-promoted tools are still called directly; they
                    // must not get the first-search guidance of wrapped calls.
                    if successful_search && deferred.contains(&tool.name) {
                        let list = newly_loaded.get_or_insert_with(Vec::new);
                        if !list.contains(&tool.name) {
                            list.push(tool.name.clone());
                        }
                    }
                }
                if successful_search && let Some(pending) = pending.as_mut() {
                    pending.insert(tool.name.clone());
                }
            }
            let _ = content;
            // A removed reference does not cut a run: the original "filter, then expand"
            // merging stays.
        }
        if let (Some(content), Some(list)) = (content.as_mut(), definitions.as_ref()) {
            content.push(local_definitions_block(list));
        }
        if let (Some(content), Some(list)) = (content.as_mut(), newly_loaded.as_ref()) {
            content.push(text_block(local_tools_loaded_reminder(list)));
        }
        if let (Some(content), Some(list)) = (content.as_mut(), already_loaded.as_ref()) {
            content.push(text_block(local_tools_already_loaded_reminder(list)));
        }
        projected.push(match content {
            None => entry.clone(),
            Some(content) => {
                let content = if content.is_empty() {
                    vec![text_block(if mode == ResolvedToolSearchMode::Off {
                        "[Tool references removed - tool search not enabled]".to_string()
                    } else {
                        "[Tool references removed - tools no longer available]".to_string()
                    })]
                } else {
                    content
                };
                let mut message_entry = message_entry.clone();
                message_entry.message.content = ModelMessageContent::Blocks(content);
                RuntimeMessageEntry::Message(message_entry)
            }
        });
    }
    ProjectedToolReferences {
        entries: projected,
        loaded_tool_call_ids,
    }
}

fn text_block(text: String) -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(ModelTextContentBlock { text })
}

fn local_definitions_block(definitions: &[String]) -> ModelMessageContentBlock {
    text_block(format!(
        "<functions>\n{}\n</functions>",
        definitions.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn entries(value: Value) -> Vec<RuntimeMessageEntry> {
        serde_json::from_value(value).expect("the test entries parse")
    }

    fn sorted(set: &HashSet<String>) -> Vec<&str> {
        let mut names: Vec<&str> = set.iter().map(String::as_str).collect();
        names.sort_unstable();
        names
    }

    #[test]
    // lanes/t8/step7_probe.ts: `metadata` and `metadata_empty`.
    fn compact_discovery_metadata_copies_the_two_fields() {
        let tools = ["Grep".to_string(), "mcp__x__y".to_string()];
        let metadata = compact_discovery_metadata(CompactDiscoveryMetadataInput {
            boundary_id: "b-1",
            pre_compact_discovered_tools: Some(&tools),
        });
        assert_eq!(metadata.boundary_id, "b-1");
        assert_eq!(
            metadata.pre_compact_discovered_tools,
            Some(vec!["Grep".to_string(), "mcp__x__y".to_string()])
        );
        let empty = compact_discovery_metadata(CompactDiscoveryMetadataInput {
            boundary_id: "b-2",
            pre_compact_discovered_tools: None,
        });
        assert_eq!(empty.pre_compact_discovered_tools, Some(Vec::new()));
    }

    #[test]
    // lanes/t8/step7_probe.ts: `history` and `discovered_empty`.
    fn the_history_collects_references_of_successful_tool_results_and_boundaries() {
        let history = collect_tool_search_history(&entries(json!([
            {
                "kind": "attachment",
                "content": "boundary",
                "metadata": {
                    "source": "real_user",
                    "compactBoundary": { "boundaryId": "b", "preCompactDiscoveredTools": ["Old"] },
                },
            },
            {
                "kind": "message",
                "message": {
                    "role": "tool",
                    "toolCallId": "c1",
                    "toolName": "ToolSearch",
                    "content": [
                        { "type": "tool_reference", "toolName": "Grep" },
                        { "type": "text", "text": "x" },
                    ],
                },
            },
            {
                "kind": "message",
                "message": {
                    "role": "tool",
                    "isError": true,
                    "content": [{ "type": "tool_reference", "toolName": "Failed" }],
                },
            },
            {
                "kind": "message",
                "message": {
                    "role": "assistant",
                    "content": [{ "type": "tool_reference", "toolName": "NotTool" }],
                },
            },
            { "kind": "message", "message": { "role": "tool", "content": "plain text" } },
        ])));
        assert_eq!(sorted(&history.discovered), ["Grep", "Old"]);
        assert_eq!(sorted(&history.pre_compact_discovered_tools), ["Old"]);
        assert_eq!(
            collect_discovered_tools(&entries(json!([]))),
            HashSet::new()
        );
    }
}
