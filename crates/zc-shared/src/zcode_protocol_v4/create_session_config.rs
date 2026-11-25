//! Port of `packages/shared/src/zcode-protocol-v4/create-session-config.ts`: the requested
//! configuration of `createSession`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, boolean, enum_, object, string};

use super::session_config::SessionFollowupMode;
use crate::model_selection::{ModelSelection, model_selection_schema};

/// `createSessionRequestedConfigSchema`.
pub fn create_session_requested_config_schema() -> Schema {
    object([
        ("modelSelection", model_selection_schema().optional()),
        ("provider", string().optional()),
        ("model", string().optional()),
        ("thought", string().optional()),
        ("followupMode", enum_(&["queue", "guide"]).optional()),
        // Bugfix: createSession.config expresses "fields the request overrides" and must not
        // reuse the snapshot's sessionConfigStateSchema.partial(); for compatibility with old
        // snapshots the snapshot gives mode default("build"), which would turn "no mode sent"
        // into "the request switches back to build" and override the workspace default yolo.
        ("mode", string().optional()),
        ("planEnabled", boolean().optional()),
    ])
}

/// The type inferred from [`create_session_requested_config_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionRequestedConfig {
    /// The requested model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The thinking level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    /// The follow-up mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followup_mode: Option<SessionFollowupMode>,
    /// The collaboration mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Whether planning is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mode_has_no_default() {
        let parsed = create_session_requested_config_schema()
            .parse(&json!({"followupMode": "guide", "extra": 1}))
            .expect("valid");
        assert_eq!(parsed, json!({"followupMode": "guide"}));
        let typed: CreateSessionRequestedConfig =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(typed.mode, None);
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !create_session_requested_config_schema()
                .safe_parse(&json!({"followupMode": "later"}))
                .success
        );
    }
}
