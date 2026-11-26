//! Port of `packages/shared/src/zcode-protocol-v4/session-config.ts`: the session configuration
//! state of the snapshot and the record of a registry fallback model transition.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, literal, object, string};

use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::zcode_task_types_core::literal_tag;

// Config.

/// `sessionConfigStateSchema`.
pub fn session_config_state_schema() -> Schema {
    object([
        ("modelSelection", model_selection_schema().optional()),
        ("provider", string()),
        ("model", string()),
        ("thought", string()),
        // The thinking levels are a capability of the current model, not a workspace / UI
        // preference. The default only serves old snapshots; a new agent must project the
        // actual set from the runtime.
        (
            "thoughtLevels",
            array(string()).default_(serde_json::json!([])),
        ),
        ("followupMode", enum_(&["queue", "guide"])),
        // Additive (evolution of a frozen surface, judged like meta): the agent collaboration
        // mode (core CollaborationMode). It must carry a default so old snapshots and old
        // senders still parse; the projection is updated by the SessionModeChanged event.
        ("mode", string().default_("build")),
        ("planEnabled", boolean().optional()),
        (
            "permissionGrant",
            object([("interactionId", string().min(1))]).optional(),
        ),
        (
            "planTransition",
            object([("toolCallId", string()), ("planEnabled", boolean())]).optional(),
        ),
    ])
}

crate::wire_string_enum! {
    /// The follow-up mode of a session: queue the next message or guide the running turn.
    pub enum SessionFollowupMode {
        /// `"queue"`
        Queue = "queue",
        /// `"guide"`
        Guide = "guide",
    }
}

/// An explicit approval result; a draft consumes it once per interactionId, an ordinary mode
/// update does not reset it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfigPermissionGrant {
    /// The interaction id.
    pub interaction_id: String,
}

/// The association of the latest tool transition, for directed draft synchronization; it adds
/// no visible history event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfigPlanTransition {
    /// The tool call id.
    pub tool_call_id: String,
    /// Whether planning is enabled after the transition.
    pub plan_enabled: bool,
}

fn default_mode() -> String {
    "build".to_string()
}

/// The type inferred from [`session_config_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfigState {
    /// The sparse selection intent the session accepted and persisted; provider / model /
    /// thought are only the UI's effective projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// The thinking level.
    pub thought: String,
    /// The thinking levels of the current model.
    #[serde(default)]
    pub thought_levels: Vec<String>,
    /// The follow-up mode.
    pub followup_mode: SessionFollowupMode,
    /// The collaboration mode.
    #[serde(default = "default_mode")]
    pub mode: String,
    /// Whether planning is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// The explicit approval result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_grant: Option<SessionConfigPermissionGrant>,
    /// The latest tool transition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_transition: Option<SessionConfigPlanTransition>,
}

/// `sessionModelTransitionSchema`.
pub fn session_model_transition_schema() -> Schema {
    object([
        ("eventId", string().min(1)),
        ("origin", literal("registryFallback")),
        (
            "from",
            object([("provider", string()), ("model", string())]),
        ),
        ("to", object([("provider", string()), ("model", string())])),
    ])
}

literal_tag!(
    /// `origin: "registryFallback"`.
    SessionModelTransitionOrigin => "registryFallback"
);

/// One side of a model transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModelTransitionModel {
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
}

/// The type inferred from [`session_model_transition_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModelTransition {
    /// The event id.
    pub event_id: String,
    /// `"registryFallback"`.
    pub origin: SessionModelTransitionOrigin,
    /// The model before.
    pub from: SessionModelTransitionModel,
    /// The model after.
    pub to: SessionModelTransitionModel,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn old_snapshot_gets_defaults() {
        let parsed = session_config_state_schema()
            .parse(&json!({"provider": "p", "model": "m", "thought": "t",
                "followupMode": "queue"}))
            .expect("valid");
        assert_eq!(
            parsed,
            json!({"provider": "p", "model": "m", "thought": "t", "thoughtLevels": [],
                "followupMode": "queue", "mode": "build"})
        );
        let typed: SessionConfigState =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !session_config_state_schema()
                .safe_parse(&json!({"provider": "p", "model": "m", "thought": "t",
                    "followupMode": "queue", "permissionGrant": {"interactionId": ""}}))
                .success
        );
    }

    #[test]
    fn transition_round_trips() {
        let value = json!({"eventId": "e", "origin": "registryFallback",
            "from": {"provider": "a", "model": "b"}, "to": {"provider": "c", "model": "d"}});
        let parsed = session_model_transition_schema()
            .parse(&value)
            .expect("valid");
        let typed: SessionModelTransition =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert!(
            !session_model_transition_schema()
                .safe_parse(&json!({"eventId": "e", "origin": "other",
                    "from": {"provider": "a", "model": "b"},
                    "to": {"provider": "c", "model": "d"}}))
                .success
        );
    }
}
