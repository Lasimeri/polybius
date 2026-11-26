//! Port of `packages/shared/src/subagent-runtime-config.ts`: the runtime state of subagents
//! (disabled agents, model overrides) and the configuration snapshot sent to the runtime.
//!
//! Differences from the TypeScript: the return value of `resolveSubagentRuntimeProfiles` (an
//! anonymous object) is [`ResolvedSubagentRuntimeProfiles`]; the override record of plugin agents
//! is a `BTreeMap` of typed values (serialized in sorted key order, where the TypeScript keeps
//! insertion order; the schema output of a parse keeps the input order).

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, array, discriminated_union, literal, object, record, string};

use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::subagent_profile::{AgentProfile, AgentProfileSource, agent_profile_schema};
use crate::subagents_types::{AgentScope, AgentSource, AgentStateIdInput, create_agent_state_id};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

fn built_in_model_selection_overrides_schema() -> Schema {
    object([
        ("Explore", model_selection_schema().optional()),
        ("general-purpose", model_selection_schema().optional()),
    ])
    .strict()
}

fn plugin_agent_model_selection_overrides_schema() -> Schema {
    record(string(), model_selection_schema())
}

/// `subagentRuntimeStateSchema`.
pub fn subagent_runtime_state_schema() -> Schema {
    object([
        ("disabledAgentIds", array(string())),
        (
            "builtInModelSelectionOverrides",
            built_in_model_selection_overrides_schema(),
        ),
        (
            "pluginAgentModelSelectionOverrides",
            plugin_agent_model_selection_overrides_schema(),
        ),
    ])
    .strict()
}

/// The model overrides of the built-in agents.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltInModelSelectionOverrides {
    /// The override of `Explore`.
    #[serde(rename = "Explore", default, skip_serializing_if = "Option::is_none")]
    pub explore: Option<ModelSelection>,
    /// The override of `general-purpose`.
    #[serde(
        rename = "general-purpose",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub general_purpose: Option<ModelSelection>,
}

/// The type inferred from [`subagent_runtime_state_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubagentRuntimeState {
    /// The disabled agent state ids.
    pub disabled_agent_ids: Vec<String>,
    /// The model overrides of the built-in agents.
    pub built_in_model_selection_overrides: BuiltInModelSelectionOverrides,
    /// The model overrides of plugin agents, by state id.
    pub plugin_agent_model_selection_overrides: BTreeMap<String, ModelSelection>,
}

/// The snapshot is already parsed; the fallback of a failed read must not be confused with an
/// RPC disconnection error.
pub fn subagent_runtime_config_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("ready")),
                (
                    "profiles",
                    array(agent_profile_schema().refine(
                        |profile| profile.get("source") != Some(&Value::from("built-in")),
                        None,
                    )),
                ),
                (
                    "builtInModelSelectionOverrides",
                    built_in_model_selection_overrides_schema(),
                ),
                (
                    "pluginAgentModelSelectionOverrides",
                    plugin_agent_model_selection_overrides_schema(),
                ),
            ])
            .strict(),
            object([("kind", literal("built-in-fallback"))]).strict(),
        ],
    )
}

literal_tag!(
    /// `kind: "ready"`.
    SubagentRuntimeConfigReadyKind => "ready"
);
literal_tag!(
    /// `kind: "built-in-fallback"`.
    SubagentRuntimeConfigFallbackKind => "built-in-fallback"
);

/// The parsed runtime configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubagentRuntimeConfigReady {
    /// `"ready"`.
    pub kind: SubagentRuntimeConfigReadyKind,
    /// The non-built-in profiles.
    pub profiles: Vec<AgentProfile>,
    /// The model overrides of the built-in agents.
    pub built_in_model_selection_overrides: BuiltInModelSelectionOverrides,
    /// The model overrides of plugin agents.
    pub plugin_agent_model_selection_overrides: BTreeMap<String, ModelSelection>,
}

/// The fallback to the built-in agents.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentRuntimeConfigFallback {
    /// `"built-in-fallback"`.
    pub kind: SubagentRuntimeConfigFallbackKind,
}

tagged_union! {
    /// The type inferred from [`subagent_runtime_config_schema`].
    pub enum SubagentRuntimeConfig ("kind") {
        /// `kind: "ready"`.
        Ready(SubagentRuntimeConfigReady) = "ready",
        /// `kind: "built-in-fallback"`.
        BuiltInFallback(SubagentRuntimeConfigFallback) = "built-in-fallback",
    }
}

/// The result of [`resolve_subagent_runtime_profiles`].
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSubagentRuntimeProfiles {
    /// The enabled profiles.
    pub profiles: Vec<AgentProfile>,
    /// The model overrides of the built-in agents.
    pub built_in_model_selection_overrides: BuiltInModelSelectionOverrides,
    /// The model overrides of plugin agents.
    pub plugin_agent_model_selection_overrides: BTreeMap<String, ModelSelection>,
}

/// Composes the result from the parse cache only; enabling or disabling does not read or parse
/// Markdown again.
pub fn resolve_subagent_runtime_profiles(
    profiles: &[AgentProfile],
    state: &SubagentRuntimeState,
) -> ResolvedSubagentRuntimeProfiles {
    let disabled: HashSet<&str> = state
        .disabled_agent_ids
        .iter()
        .map(String::as_str)
        .collect();
    ResolvedSubagentRuntimeProfiles {
        profiles: profiles
            .iter()
            .filter(|profile| {
                profile.source != AgentProfileSource::User
                    || !disabled.contains(
                        create_agent_state_id(AgentStateIdInput {
                            name: &profile.name,
                            scope: AgentScope::User,
                            source: AgentSource::User,
                        })
                        .as_str(),
                    )
            })
            .cloned()
            .collect(),
        built_in_model_selection_overrides: state.built_in_model_selection_overrides.clone(),
        plugin_agent_model_selection_overrides: state
            .plugin_agent_model_selection_overrides
            .clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn state_and_config_round_trip() {
        let state = json!({
            "disabledAgentIds": ["user:user:reviewer"],
            "builtInModelSelectionOverrides": {"Explore": {"providerId": "p", "modelId": "m"}},
            "pluginAgentModelSelectionOverrides": {}
        });
        let parsed = subagent_runtime_state_schema()
            .parse(&state)
            .expect("valid state");
        let typed: SubagentRuntimeState =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !subagent_runtime_state_schema()
                .safe_parse(&json!({"disabledAgentIds": [],
                    "builtInModelSelectionOverrides": {"Other": {}},
                    "pluginAgentModelSelectionOverrides": {}}))
                .success
        );
        let fallback = json!({"kind": "built-in-fallback"});
        let typed: SubagentRuntimeConfig = zc_schema::typed::from_value(
            subagent_runtime_config_schema()
                .parse(&fallback)
                .expect("valid"),
        )
        .expect("deserializes");
        assert!(matches!(typed, SubagentRuntimeConfig::BuiltInFallback(_)));
        let resolved = resolve_subagent_runtime_profiles(&[], &typed_state(&state));
        assert!(resolved.profiles.is_empty());
    }

    fn typed_state(value: &Value) -> SubagentRuntimeState {
        serde_json::from_value(value.clone()).expect("state")
    }
}
