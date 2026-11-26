//! Port of `packages/shared/src/zcode-protocol-v4/workspace-config.ts`: the workspace-config topic
//! (an additive addition of v4), the live data source of the workspace-level configuration
//! catalogue.
//!
//! Background: in the old protocol the provider registry and the hot update of the model
//! catalogue went down through the per-session `state.updated` (a settings patch), which the
//! host-side `zcodeTaskIndexSyncer` turned into a `workspace_config_options_update` broadcast to
//! the UI. The old `session/subscribe` + `state.updated` vocabulary does not carry a
//! configuration catalogue, so it all goes through this topic.
//!
//! Semantics: conflated latest state (like sessions-index); the payload is the workspace-level
//! configuration catalogue plus the slash command catalogue. Note this is workspace level, not
//! session level: the session-level `current` selection is in the `config`
//! (`sessionConfigStateSchema`) of the conversation topic; the `currentValue` of this topic is
//! the workspace default.
//!
//! Discipline: additive evolution. A new topic or a new optional field is legal; changing the
//! shape of an existing field is not.
//!
//! Differences from the TypeScript:
//! - Inline `z.enum` fields are named enums `<Type><Field>`; `currentValue`
//!   (`z.union([z.string(), z.boolean()])`) is the untagged enum [`WorkspaceConfigOptionValue`].
//! - `protocolVersion: z.literal(1)` is a `u64` (the schema still accepts only `1`).
//! - The one-member discriminated union `workspaceConfigDeltaSchema` is an enum tagged `op`.

use serde::{Deserialize, Serialize};
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, object, string, union,
};

/// Aligned with the structure of the host-side `ZCodeConfigSelectValue`
/// (zcode-task-types-core): the syncer forwards `workspace_config_options_update` with zero
/// mapping, so the downstream `useZCodeConfig` consumers do not change.
pub fn workspace_config_select_value_schema() -> Schema {
    object([
        ("value", string()),
        ("name", string()),
        ("description", string().optional()),
        // Where the value comes from: the native model list or an item injected on the session
        // side (UI dedup and display control).
        ("origin", enum_(&["native", "injected"]).optional()),
        // The provider/group id the model option belongs to (provider -> model grouped
        // selection).
        ("modelProviderId", string().optional()),
        ("modelProviderName", string().optional()),
        // Absent means an old payload / unknown capability; an empty array means the catalogue
        // knows there is no selectable reasoning level.
        ("modelThoughtLevels", array(string()).optional()),
        ("modelDefaultThoughtLevel", string().optional()),
    ])
}

/// Where a select value comes from (`origin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceConfigSelectValueOrigin {
    /// The native model list.
    Native,
    /// Injected on the session side.
    Injected,
}

/// The type inferred from [`workspace_config_select_value_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfigSelectValue {
    /// The value.
    pub value: String,
    /// The display name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Where the value comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<WorkspaceConfigSelectValueOrigin>,
    /// The provider/group id the model option belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provider_id: Option<String>,
    /// The provider/group name the model option belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_provider_name: Option<String>,
    /// The selectable reasoning levels of the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_thought_levels: Option<Vec<String>>,
    /// The default reasoning level of the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_default_thought_level: Option<String>,
}

/// Aligned with the structure of the host-side `ZCodeConfigOption` (id: model / mode /
/// thought_level / custom).
pub fn workspace_config_option_schema() -> Schema {
    object([
        ("id", string()),
        ("name", string()),
        ("description", string().optional()),
        ("category", string().optional()),
        ("type", enum_(&["select", "boolean"])),
        ("currentValue", union(vec![string(), boolean()])),
        (
            "options",
            array(workspace_config_select_value_schema()).optional(),
        ),
    ])
}

/// The kind of a configuration option (`type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceConfigOptionType {
    /// A choice among values.
    Select,
    /// A switch.
    Boolean,
}

/// The current value of an option (`z.union([z.string(), z.boolean()])`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceConfigOptionValue {
    /// A string value.
    Text(String),
    /// A boolean value.
    Flag(bool),
}

/// The type inferred from [`workspace_config_option_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfigOption {
    /// The option id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The kind of the option.
    #[serde(rename = "type")]
    pub type_: WorkspaceConfigOptionType,
    /// The workspace default.
    pub current_value: WorkspaceConfigOptionValue,
    /// The selectable values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<WorkspaceConfigSelectValue>>,
}

/// The slash command catalogue (workspace level; aligned with the host-side
/// `ZCodeSlashCommand`).
pub fn workspace_slash_command_schema() -> Schema {
    object([
        ("name", string()),
        ("description", string()),
        ("inputHint", string().optional()),
        ("source", enum_(&["builtin", "custom"]).optional()),
    ])
}

/// Where a slash command comes from (`source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceSlashCommandSource {
    /// Built into the product.
    Builtin,
    /// Defined by the user.
    Custom,
}

/// The type inferred from [`workspace_slash_command_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSlashCommand {
    /// The command name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The hint of the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hint: Option<String>,
    /// Where the command comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<WorkspaceSlashCommandSource>,
}

/// The payload of the topic itself: replace-whole semantics (conflated latest state, never a
/// deep merge, the same discipline).
pub fn workspace_config_state_schema() -> Schema {
    object([
        ("configOptions", array(workspace_config_option_schema())),
        ("slashCommands", array(workspace_slash_command_schema())),
    ])
}

/// The type inferred from [`workspace_config_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfigState {
    /// The configuration options.
    pub config_options: Vec<WorkspaceConfigOption>,
    /// The slash commands.
    pub slash_commands: Vec<WorkspaceSlashCommand>,
}

/// The snapshot of the topic.
pub fn workspace_config_snapshot_schema() -> Schema {
    object([
        ("protocolVersion", literal(1)),
        ("workspaceId", string()),
        // The host-level configuration log generation (isomorphic to the `logEpoch` of
        // sessions-index, independent of it).
        ("logEpoch", string()),
        ("config", workspace_config_state_schema()),
    ])
}

/// The type inferred from [`workspace_config_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceConfigSnapshot {
    /// Always `1`.
    pub protocol_version: u64,
    /// The workspace.
    pub workspace_id: String,
    /// The configuration log generation.
    pub log_epoch: String,
    /// The configuration state.
    pub config: WorkspaceConfigState,
}

/// The delta set deliberately has only one op: the configuration catalogue is a small
/// replace-whole state, with no field-level increments.
pub fn workspace_config_delta_schema() -> Schema {
    discriminated_union(
        "op",
        vec![object([
            ("op", literal("config.updated")),
            ("config", workspace_config_state_schema()),
        ])],
    )
}

/// The type inferred from [`workspace_config_delta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum WorkspaceConfigDelta {
    /// `op: "config.updated"`: the whole state is replaced.
    #[serde(rename = "config.updated")]
    ConfigUpdated {
        /// The new configuration state.
        config: WorkspaceConfigState,
    },
}

const WORKSPACE_CONFIG_TOPIC_PREFIX: &str = "workspace-config/";

/// The workspace-config topic key (the dual of [`parse_workspace_config_topic`]).
pub fn workspace_config_topic(workspace_id: &str) -> String {
    format!("{WORKSPACE_CONFIG_TOPIC_PREFIX}{workspace_id}")
}

/// Parses a workspace-config topic key (`"workspace-config/<workspaceId>"`).
pub fn parse_workspace_config_topic(topic: &str) -> Option<String> {
    let workspace_id = topic.strip_prefix(WORKSPACE_CONFIG_TOPIC_PREFIX)?;
    if workspace_id.is_empty() {
        None
    } else {
        Some(workspace_id.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn golden_state() -> Value {
        json!({
            "configOptions": [
                {
                    "id": "model",
                    "name": "Model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "anthropic/haiku-4.5",
                    "options": [{
                        "value": "anthropic/haiku-4.5",
                        "name": "Haiku 4.5",
                        "description": "fast",
                        "modelProviderId": "anthropic",
                        "modelProviderName": "Anthropic",
                        "modelThoughtLevels": ["low", "medium", "high", "xhigh"],
                        "modelDefaultThoughtLevel": "medium"
                    }]
                },
                {
                    "id": "mode",
                    "name": "Mode",
                    "category": "mode",
                    "type": "select",
                    "currentValue": "build",
                    "options": [{"value": "build", "name": "Ask before changes"}]
                }
            ],
            "slashCommands": [
                {"name": "compact", "description": "Compact the session", "source": "builtin"},
                {"name": "goal", "description": "Run toward a goal", "inputHint": "<objective>"}
            ]
        })
    }

    fn round_trip<T>(schema: &Schema, sample: &Value) -> T
    where
        T: serde::de::DeserializeOwned + Serialize,
    {
        let parsed = schema.parse(sample).expect("the sample is valid");
        assert_eq!(&parsed, sample);
        let typed: T = zc_schema::typed::from_value(parsed).expect("the sample deserializes");
        let back = serde_json::to_value(&typed).expect("the value serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(sample)
        );
        typed
    }

    #[test]
    fn topic_key_construction_and_parsing_are_dual() {
        assert_eq!(workspace_config_topic("/repo"), "workspace-config//repo");
        assert_eq!(
            parse_workspace_config_topic(&workspace_config_topic("/repo")).as_deref(),
            Some("/repo")
        );
        assert_eq!(parse_workspace_config_topic("workspace-config/"), None);
        assert_eq!(parse_workspace_config_topic("sessions-index//repo"), None);
        assert_eq!(parse_workspace_config_topic(""), None);
    }

    #[test]
    fn the_golden_state_round_trips_and_aligns_with_the_host_shapes() {
        let state: WorkspaceConfigState =
            round_trip(&workspace_config_state_schema(), &golden_state());
        assert_eq!(state.config_options[0].id, "model");
        assert_eq!(
            state.config_options[0].type_,
            WorkspaceConfigOptionType::Select
        );
        assert_eq!(
            state.config_options[0].current_value,
            WorkspaceConfigOptionValue::Text("anthropic/haiku-4.5".to_owned())
        );
        assert_eq!(state.slash_commands[0].name, "compact");
        assert_eq!(
            state.slash_commands[0].source,
            Some(WorkspaceSlashCommandSource::Builtin)
        );
        assert_eq!(
            state.slash_commands[1].input_hint.as_deref(),
            Some("<objective>")
        );
    }

    #[test]
    fn a_boolean_option_and_unknown_keys() {
        let schema = workspace_config_option_schema();
        let sample =
            json!({"id": "think", "name": "Think", "type": "boolean", "currentValue": true});
        let option: WorkspaceConfigOption = round_trip(&schema, &sample);
        assert_eq!(option.current_value, WorkspaceConfigOptionValue::Flag(true));
        // The object schemas are not strict: an unknown key is stripped.
        let extra = json!({"id": "think", "name": "Think", "type": "boolean",
            "currentValue": false, "future": 1});
        let parsed = schema.parse(&extra).expect("unknown keys are stripped");
        assert_eq!(
            parsed,
            json!({"id": "think", "name": "Think", "type": "boolean", "currentValue": false})
        );
        assert!(
            !schema
                .safe_parse(&json!({"id": "x", "name": "x", "type": "range", "currentValue": 1}))
                .success
        );
    }

    #[test]
    fn the_snapshot_and_the_delta_round_trip() {
        let snapshot = json!({
            "protocolVersion": 1,
            "workspaceId": "/repo",
            "logEpoch": "epoch-a",
            "config": golden_state()
        });
        let typed: WorkspaceConfigSnapshot =
            round_trip(&workspace_config_snapshot_schema(), &snapshot);
        assert_eq!(typed.protocol_version, 1);
        let delta = json!({"op": "config.updated", "config": golden_state()});
        let typed: WorkspaceConfigDelta = round_trip(&workspace_config_delta_schema(), &delta);
        let WorkspaceConfigDelta::ConfigUpdated { config } = typed;
        assert_eq!(config.slash_commands.len(), 2);
    }

    #[test]
    fn rejects_an_unknown_delta_op_and_an_illegal_snapshot() {
        let patched = json!({"op": "config.patched", "config": golden_state()});
        assert!(!workspace_config_delta_schema().safe_parse(&patched).success);
        let version3 = json!({
            "protocolVersion": 3,
            "workspaceId": "/repo",
            "logEpoch": "e",
            "config": golden_state()
        });
        assert!(
            !workspace_config_snapshot_schema()
                .safe_parse(&version3)
                .success
        );
    }
}
