//! Port of `apps/zcode-cli/packages/contracts/src/tools/list-models.ts`: the ListModels tool,
//! which lists the models configured on this host.
//!
//! A read-only discovery surface without side effects that serves one thing: the main agent
//! picks a subagent model for a workflow run (`subagent_model` of `CreateWorkflow` /
//! `AmendWorkflow`). It is not a model switch: this tool cannot change the session's own model,
//! the main agent always stays on the one the user chose.
//!
//! It and the resolver are **two complementary paths**: first pass the name the user said
//! directly, and when it cannot be resolved the tool sends it back with candidates; this tool is
//! the active path ("which models do we have?"). Both read the same live catalogue
//! (`interfaces::model_catalog_port::ModelCatalogPort`).
//!
//! Differences from the TypeScript: the JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const LIST_MODELS_TOOL_NAME: &str = "ListModels";

/// The input of ListModels: no parameters.
pub fn list_models_input_schema() -> Schema {
    // The same constraint as ListSavedWorkflows: no input at all. No filter, paging or fuzzy
    // query: the catalogue is a table of a few dozen rows, and every extra knob is one more place
    // that makes the model think "the list is incomplete".
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The type inferred from [`list_models_input_schema`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListModelsInput {}

/// `ListModelsInputJsonSchema`.
pub fn list_models_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_models_input_schema())
}

/// One row of the catalogue. `id` is the canonical form that can be put **verbatim** into
/// `subagent_model`.
pub fn list_models_entry_schema() -> Schema {
    object([
        // The canonical form `providerId/modelId` (without the reasoning level; append
        // `$level` for one).
        ("id", string()),
        ("providerId", string()),
        ("modelId", string()),
        // The human-readable provider name; absent when the registry gives none.
        ("providerLabel", string().optional()),
        // The valid `$level` values. A model without levels has an empty list, so the reader
        // knows that appending `$` is wrong.
        ("reasoningLevels", array(string())),
        // The level used without `$level`; absent when `reasoningLevels` is empty.
        ("defaultReasoningLevel", string().optional()),
        ("contextWindow", number().optional()),
        // Why the model cannot be used; absent when it can (not an empty string).
        ("disabledReason", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`list_models_entry_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListModelsEntry {
    /// `providerId/modelId`.
    pub id: String,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The human-readable provider name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The valid `$level` values.
    pub reasoning_levels: Vec<String>,
    /// The level used without `$level`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_level: Option<String>,
    /// The context window.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub context_window: Option<f64>,
    /// Why the model cannot be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// The output of ListModels.
pub fn list_models_output_schema() -> Schema {
    object([
        // The model the session uses right now (canonical form). **Only a coordinate, not a
        // recommendation**: a subagent that omits `subagent_model` runs exactly this one, so
        // "set the subagent to this one" does nothing. Absent when no row of the catalogue
        // matches.
        ("current", string().optional()),
        ("models", array(list_models_entry_schema())),
    ])
    .strict()
}

/// The type inferred from [`list_models_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListModelsOutput {
    /// The session's current model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The catalogue.
    pub models: Vec<ListModelsEntry>,
}

/// `ListModelsOutputJsonSchema`.
pub fn list_models_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_models_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_empty_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_list_models_input`).
        assert_eq!(
            serde_json::to_string(&list_models_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
