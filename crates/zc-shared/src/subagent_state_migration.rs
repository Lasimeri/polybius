//! Port of `packages/shared/src/subagent-state-migration.ts`: importing the model selections of
//! the stored subagent state (the storage migration entry).
//!
//! Difference from the TypeScript: the input and output records are `serde_json::Map`s; the two
//! override maps are written in the key order the TypeScript builds them (`Explore`, then
//! `general-purpose`; plugin ids in `Object.entries` order).

use serde_json::{Map, Value};

use crate::legacy_model_provider_identity::{
    migrate_legacy_model_provider_id, migrate_legacy_official_glm_model_id,
};
use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::subagent_markdown_selection::parse_subagent_markdown_selection;
use crate::subagents_types::parse_plugin_subagent_model_selection_overrides;

fn record(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(record)) => record.clone(),
        _ => Map::new(),
    }
}

/// The frontmatter-like input of `parseSubagentMarkdownSelection`.
fn markdown_fields(model: Option<&Value>, thought_level: Option<&Value>) -> Map<String, Value> {
    let mut fields = Map::new();
    if let Some(model) = model {
        fields.insert("model".to_string(), model.clone());
    }
    if let Some(thought_level) = thought_level {
        fields.insert("thoughtLevel".to_string(), thought_level.clone());
    }
    fields
}

/// Applies the provider migration of a legacy selection.
fn migrate_selection(selection: ModelSelection, migrate_model_id: bool) -> ModelSelection {
    let provider_id = if selection.provider_id.starts_with("builtin:") {
        migrate_legacy_model_provider_id(&selection.provider_id)
    } else {
        Some(selection.provider_id.clone())
    };
    match provider_id.filter(|id| !id.is_empty()) {
        Some(provider_id) => ModelSelection {
            model_id: if migrate_model_id {
                migrate_legacy_official_glm_model_id(&selection.provider_id, &selection.model_id)
            } else {
                selection.model_id.clone()
            },
            provider_id,
            ..selection
        },
        None => selection,
    }
}

fn to_value(selection: &ModelSelection) -> Value {
    serde_json::to_value(selection).unwrap_or(Value::Null)
}

/// Only used by the storage migration entry; the formal reader must no longer interpret the old
/// double maps or old providers.
pub fn import_subagent_state_selections(input: &Map<String, Value>) -> Map<String, Value> {
    let current = input.contains_key("builtInModelSelectionOverrides");
    let mut selections = Map::new();
    for name in ["Explore", "general-purpose"] {
        let selection = if current {
            let candidate = record(input.get("builtInModelSelectionOverrides"));
            let parsed = model_selection_schema().safe_parse_opt(candidate.get(name));
            parsed
                .data
                .filter(|_| parsed.success)
                .and_then(|data| zc_schema::typed::from_value::<ModelSelection>(data).ok())
        } else {
            parse_subagent_markdown_selection(&markdown_fields(
                record(input.get("builtInModelOverrides")).get(name),
                record(input.get("builtInThoughtLevelOverrides")).get(name),
            ))
        };
        let Some(selection) = selection else {
            continue;
        };
        // The new map is already the formal choice; old ids inside it must not keep being
        // treated as an unpublished intermediate state.
        let selection = if current {
            selection
        } else {
            migrate_selection(selection, true)
        };
        selections.insert(name.to_string(), to_value(&selection));
    }
    // The plugin double maps, like the built-in overrides, are only interpreted at storage
    // import; when the formal map exists it is authoritative, and empty / damaged values must not
    // revive an old model or level either.
    let plugin_selections: Map<String, Value> =
        if let Some(formal) = input.get("pluginAgentModelSelectionOverrides") {
            parse_plugin_subagent_model_selection_overrides(formal)
                .iter()
                .map(|(id, selection)| (id.clone(), to_value(selection)))
                .collect()
        } else {
            let models = record(input.get("pluginAgentModelOverrides"));
            let thought_levels = record(input.get("pluginAgentThoughtLevelOverrides"));
            zc_json::stringify::js_entries(&models)
                .into_iter()
                .filter_map(|(id, model)| {
                    let selection = parse_subagent_markdown_selection(&markdown_fields(
                        Some(model),
                        thought_levels.get(id),
                    ));
                    if !id.starts_with("plugin:") {
                        return None;
                    }
                    let selection = migrate_selection(selection?, true);
                    Some((id.clone(), to_value(&selection)))
                })
                .collect()
        };
    let mut output = input.clone();
    output.insert(
        "builtInModelSelectionOverrides".to_string(),
        Value::Object(selections),
    );
    output.insert(
        "pluginAgentModelSelectionOverrides".to_string(),
        Value::Object(plugin_selections),
    );
    output
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn imports_legacy_maps_and_keeps_formal_ones() {
        let legacy = json!({
            "disabledAgentIds": [],
            "builtInModelOverrides": {"Explore": "provider-a/model-b"},
            "builtInThoughtLevelOverrides": {"Explore": "high"},
            "pluginAgentModelOverrides": {"plugin:x:y": "provider-a/model-c", "other": "p/m"}
        });
        let imported = import_subagent_state_selections(legacy.as_object().expect("map"));
        assert_eq!(
            imported["builtInModelSelectionOverrides"]["Explore"]["modelId"],
            json!("model-b")
        );
        let plugins = imported["pluginAgentModelSelectionOverrides"]
            .as_object()
            .expect("map");
        assert_eq!(plugins.len(), 1);
        assert!(plugins.contains_key("plugin:x:y"));

        let formal = json!({
            "builtInModelSelectionOverrides": {"general-purpose": {"providerId": "p",
                "modelId": "m"}},
            "builtInModelOverrides": {"Explore": "provider-a/model-b"},
            "pluginAgentModelSelectionOverrides": {}
        });
        let imported = import_subagent_state_selections(formal.as_object().expect("map"));
        assert_eq!(
            imported["builtInModelSelectionOverrides"],
            json!({"general-purpose": {"providerId": "p", "modelId": "m"}})
        );
        assert_eq!(imported["pluginAgentModelSelectionOverrides"], json!({}));
    }
}
