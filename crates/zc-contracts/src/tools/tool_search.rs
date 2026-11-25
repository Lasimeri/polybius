//! Port of `apps/zcode-cli/packages/contracts/src/tools/tool-search.ts`: the ToolSearch tool
//! (deferred tool discovery) contract.
//!
//! Differences from the TypeScript:
//! - `ModelToolReferenceContentBlock` holds `toolName` only; its `type: "tool_reference"` is the
//!   tag of the enum that carries it (`PersistedToolSearchContentItem`,
//!   `crate::model::index::ModelMessageContentBlock`), so the JSON is the same.
//! - `ToolSearchInputJsonSchema` / `ToolSearchOutputJsonSchema` are functions; they call
//!   zod-to-json-schema with its default options, exactly like the TypeScript (not
//!   `toToolJsonSchema`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zc_schema::json_schema::{JsonSchemaOptions, to_json_schema};
use zc_schema::{Schema, array, enum_, literal, number, object, string, union};

use crate::model::index::JsonSchema;

/// The tool name.
pub const TOOL_SEARCH_NAME: &str = "ToolSearch";

/// `ToolSearchModeSchema`: `z.enum(["auto", "native", "local", "off"])`.
pub fn tool_search_mode_schema() -> Schema {
    enum_(&["auto", "native", "local", "off"])
}

/// How tool search runs (`ToolSearchMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolSearchMode {
    /// Pick native or local by provider support.
    #[serde(rename = "auto")]
    Auto,
    /// The provider's native tool search.
    #[serde(rename = "native")]
    Native,
    /// Local search.
    #[serde(rename = "local")]
    Local,
    /// Off.
    #[serde(rename = "off")]
    Off,
}

/// A tool search mode after `auto` is resolved (`ResolvedToolSearchMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ResolvedToolSearchMode {
    /// The provider's native tool search.
    #[serde(rename = "native")]
    Native,
    /// Local search.
    #[serde(rename = "local")]
    Local,
    /// Off.
    #[serde(rename = "off")]
    Off,
}

/// Default number of results.
pub const TOOL_SEARCH_DEFAULT_RESULTS: i64 = 5;
/// The Anthropic beta that enables native tool search.
pub const TOOL_SEARCH_BETA: &str = "advanced-tool-use-2025-11-20";

/// `ToolSearchAnnouncementSchema`: added, removed and re-added names; every re-added name must
/// also be in `addedNames`.
pub fn tool_search_announcement_schema() -> Schema {
    object([
        ("addedNames", array(string().min(1))),
        ("removedNames", array(string().min(1))),
        ("readdedNames", array(string().min(1))),
    ])
    .strict()
    .refine(
        |delta| {
            let names = |key: &str| -> Vec<Value> {
                delta
                    .get(key)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            };
            let added = names("addedNames");
            names("readdedNames")
                .iter()
                .all(|name| added.contains(name))
        },
        "Readded tool names must be included in addedNames",
    )
}

/// `ToolReferenceContentSchema`.
pub fn tool_reference_content_schema() -> Schema {
    object([
        ("type", literal("tool_reference")),
        ("toolName", string().min(1)),
    ])
    .strict()
}

/// A reference to a deferred tool in a tool result (`ModelToolReferenceContentBlock`). The
/// `type: "tool_reference"` key is the tag of the enum that holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelToolReferenceContentBlock {
    /// The referenced tool.
    pub tool_name: String,
}

/// `PersistedToolSearchContentSchema`: a non-empty array of text and tool reference blocks.
pub fn persisted_tool_search_content_schema() -> Schema {
    array(union(vec![
        object([("type", literal("text")), ("text", string())]).strict(),
        tool_reference_content_schema(),
    ]))
    .min(1)
}

/// One block of persisted tool search content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PersistedToolSearchContentItem {
    /// `{type: "text", text}`.
    #[serde(rename = "text")]
    Text {
        /// The text.
        text: String,
    },
    /// `{type: "tool_reference", toolName}`.
    #[serde(rename = "tool_reference")]
    ToolReference(ModelToolReferenceContentBlock),
}

/// `ToolSearchInputSchema`.
pub fn tool_search_input_schema() -> Schema {
    object([
        (
            "query",
            string().describe(
                "Query to find deferred tools. Use \"select:<tool_name>\" for direct selection, or keywords to search.",
            ),
        ),
        (
            "max_results",
            number()
                .optional()
                .default_(TOOL_SEARCH_DEFAULT_RESULTS)
                .describe("Maximum number of results to return (default: 5)"),
        ),
    ])
}

/// `ToolSearchOutputSchema`.
pub fn tool_search_output_schema() -> Schema {
    object([
        ("matches", array(string())),
        ("query", string()),
        ("total_deferred_tools", number()),
    ])
}

/// `ToolSearchInputJsonSchema`: the library's default emission with `required` overridden. The
/// converter treats a field with a default as optional; the model side must pass it explicitly,
/// and the execution side still fills the default first.
pub fn tool_search_input_json_schema() -> JsonSchema {
    let mut schema =
        match to_json_schema(&tool_search_input_schema(), &JsonSchemaOptions::default()) {
            Value::Object(map) => map,
            _ => JsonSchema::new(),
        };
    schema.insert("required".to_string(), json!(["query", "max_results"]));
    schema
}

/// `ToolSearchOutputJsonSchema`.
pub fn tool_search_output_json_schema() -> JsonSchema {
    match to_json_schema(&tool_search_output_schema(), &JsonSchemaOptions::default()) {
        Value::Object(map) => map,
        _ => JsonSchema::new(),
    }
}

/// What a model supports for tool search (`ToolSearchCapability`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSearchCapability {
    /// Whether the protocol supports it.
    pub protocol_supported: bool,
    /// Whether it is on by default.
    pub default_enabled: bool,
}

/// The MCP origin of a candidate tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSearchCandidateMcp {
    /// The MCP server.
    pub server_name: String,
    /// The tool's name on that server.
    pub tool_name: String,
}

/// A tool tool search can find (`ToolSearchCandidate`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSearchCandidate {
    /// The tool name.
    pub name: String,
    /// Other names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// The MCP origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<ToolSearchCandidateMcp>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Extra search terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_hint: Option<String>,
    /// Whether the tool is deferred.
    pub deferred: bool,
}

/// What a tool search call sees (`ToolSearchExecutionContext`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSearchExecutionContext {
    /// The resolved mode.
    pub mode: ResolvedToolSearchMode,
    /// Whether tool search is on.
    pub enabled: bool,
    /// The candidates.
    pub catalog: Vec<ToolSearchCandidate>,
    /// Names already discovered.
    pub discovered: HashSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcement_requires_readded_names_in_added_names() {
        let schema = tool_search_announcement_schema();
        let ok = json!({"addedNames": ["A", "B"], "removedNames": [], "readdedNames": ["B"]});
        assert!(zc_schema::zod3::safe_parse(&schema, &ok).success);
        let bad = json!({"addedNames": ["A"], "removedNames": [], "readdedNames": ["B"]});
        let error = zc_schema::zod3::parse(&schema, &bad).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Readded tool names must be included in addedNames")
        );
    }

    #[test]
    fn persisted_content_round_trips_tagged_blocks() {
        let value = json!([
            {"type": "text", "text": "found"},
            {"type": "tool_reference", "toolName": "mcp__x__y"}
        ]);
        let items: Vec<PersistedToolSearchContentItem> =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&items).unwrap(), value);
        assert!(
            zc_schema::zod3::safe_parse(&persisted_tool_search_content_schema(), &value).success
        );
        assert!(
            !zc_schema::zod3::safe_parse(&persisted_tool_search_content_schema(), &json!([]))
                .success
        );
    }

    #[test]
    fn input_json_schema_requires_both_fields() {
        let schema = tool_search_input_json_schema();
        assert_eq!(schema["required"], json!(["query", "max_results"]));
        assert_eq!(schema["properties"]["max_results"]["default"], json!(5));
    }
}
