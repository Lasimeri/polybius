//! Port of `apps/zcode-cli/packages/bootstrap/src/runtime-subagents/index.ts` (40 lines): the
//! subagents of the command line, from texts that were read elsewhere.
//!
//! DIFFERENCE OF FORM: [`subagent_profiles_from_snapshot`] answers one type for both kinds of a
//! snapshot, so the tag `kind`, which the original's answer keeps for a snapshot that is ready, is
//! not repeated in it.

use zc_shared::subagent_profile::AgentProfileParseDiagnostic;
use zc_shared::subagent_profile_parser::{
    ParseAgentProfileInput, parse_agent_profile_from_markdown,
};
use zc_shared::subagent_runtime_config::{
    BuiltInModelSelectionOverrides, ResolvedSubagentRuntimeProfiles, SubagentRuntimeConfig,
    resolve_subagent_runtime_profiles,
};

use super::contract::RuntimeSubagentConfiguration;

/// What [`parse_runtime_subagent_config`] answers.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRuntimeSubagentConfig {
    /// The profiles that are switched on, and the models the user chose.
    pub resolved: ResolvedSubagentRuntimeProfiles,
    /// What was wrong with the documents, in their order.
    pub diagnostics: Vec<AgentProfileParseDiagnostic>,
}

/// The loader of the command line on its own uses the shared parser, which reads no file, and
/// keeps where each configuration came from.
pub fn parse_runtime_subagent_config(
    configuration: &RuntimeSubagentConfiguration,
) -> ParsedRuntimeSubagentConfig {
    let mut profiles = Vec::new();
    let mut diagnostics = Vec::new();
    for document in &configuration.documents {
        let result = parse_agent_profile_from_markdown(ParseAgentProfileInput {
            content: &document.content,
            path: Some(&document.path),
            source: document.source.into(),
        });
        diagnostics.extend(result.diagnostic);
        let Some(mut profile) = result.profile else {
            continue;
        };
        let namespace = document.namespace.as_deref();
        if let Some(namespace) = namespace.filter(|namespace| !namespace.is_empty()) {
            profile.name = format!("{namespace}/{}", profile.name);
        }
        profiles.push(profile);
    }
    ParsedRuntimeSubagentConfig {
        resolved: resolve_subagent_runtime_profiles(&profiles, &configuration.state),
        diagnostics,
    }
}

/// The host has parsed everything already; after a failure there, no older template and no
/// override from the disk may be mixed in.
pub fn subagent_profiles_from_snapshot(
    snapshot: &SubagentRuntimeConfig,
) -> ResolvedSubagentRuntimeProfiles {
    match snapshot {
        SubagentRuntimeConfig::Ready(ready) => ResolvedSubagentRuntimeProfiles {
            profiles: ready.profiles.clone(),
            built_in_model_selection_overrides: ready.built_in_model_selection_overrides.clone(),
            plugin_agent_model_selection_overrides: ready
                .plugin_agent_model_selection_overrides
                .clone(),
        },
        SubagentRuntimeConfig::BuiltInFallback(_) => ResolvedSubagentRuntimeProfiles {
            profiles: Vec::new(),
            built_in_model_selection_overrides: BuiltInModelSelectionOverrides::default(),
            plugin_agent_model_selection_overrides: Vec::new(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Map, Value, json};

    use super::*;

    /// The rows of a kind of runtime_subagents_probe.out.
    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t23/runtime_subagents_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    /// The members that are not what the original answered.
    fn wrong_members(answer: &Value, expected: &Value) -> Vec<String> {
        let members = expected.as_object().expect("an answer").iter();
        members
            .filter(|(key, value)| *key != "kind" && answer.get(key.as_str()) != Some(*value))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The plugins' agents with an override, in their order: two maps are equal whatever the order
    /// of their keys.
    fn override_ids(answer: &Value) -> Vec<String> {
        let overrides = answer["pluginAgentModelSelectionOverrides"].as_object();
        overrides.expect("the overrides").keys().cloned().collect()
    }

    /// The answer as the original's JSON has it.
    pub(crate) fn members(resolved: &ResolvedSubagentRuntimeProfiles) -> Value {
        let overrides = resolved.plugin_agent_model_selection_overrides.iter();
        let overrides = overrides.map(|(id, selection)| (id.clone(), json!(selection)));
        json!({
            "profiles": resolved.profiles,
            "builtInModelSelectionOverrides": resolved.built_in_model_selection_overrides,
            "pluginAgentModelSelectionOverrides": overrides.collect::<Map<_, _>>(),
        })
    }

    #[test]
    fn documents_give_the_profiles_and_diagnostics_of_the_original() {
        let rows = rows("parse");
        assert_eq!(rows.len(), 20);
        for row in rows {
            let configuration = json!({ "documents": row["documents"], "state": row["state"] });
            let configuration = serde_json::from_value(configuration).expect("a configuration");
            let parsed = parse_runtime_subagent_config(&configuration);
            let mut answer = members(&parsed.resolved);
            answer["diagnostics"] = json!(parsed.diagnostics);
            let wrong = wrong_members(&answer, &row["answer"]);
            assert!(wrong.is_empty(), "{}: {wrong:?}", row["name"]);
            assert_eq!(
                override_ids(&answer),
                override_ids(&row["answer"]),
                "{}",
                row["name"]
            );
        }
    }

    #[test]
    fn a_snapshot_is_taken_as_it_is_or_leaves_nothing() {
        let rows = rows("snapshot");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let snapshot = serde_json::from_value(row["snapshot"].clone()).expect("a snapshot");
            let answer = members(&subagent_profiles_from_snapshot(&snapshot));
            let wrong = wrong_members(&answer, &row["answer"]);
            assert!(wrong.is_empty(), "{}: {wrong:?}", row["name"]);
        }
    }
}
