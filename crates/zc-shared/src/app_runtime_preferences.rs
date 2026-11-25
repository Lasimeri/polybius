//! Port of `packages/shared/src/app-runtime-preferences.ts`: app runtime preferences and the
//! payload broadcast when they change.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, boolean, enum_, object};

/// How tool search runs.
pub fn app_tool_search_mode_schema() -> Schema {
    enum_(&["auto", "local", "off"])
}

/// The type inferred from [`app_tool_search_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppToolSearchMode {
    /// `"auto"`
    Auto,
    /// `"local"`
    Local,
    /// `"off"`
    Off,
}

/// The broadcast channel that announces changed app runtime preferences.
pub const APP_RUNTIME_PREFERENCES_CHANGED_BROADCAST_CHANNEL: &str =
    "settings:app-runtime-preferences";

/// The environment variable that scales the clock of the ask-user-question auto resolution in
/// end-to-end tests.
pub const ASK_USER_QUESTION_E2E_CLOCK_SCALE_ENV: &str = "ZCODE_E2E_ASK_USER_QUESTION_CLOCK_SCALE";

/// The payload of [`APP_RUNTIME_PREFERENCES_CHANGED_BROADCAST_CHANNEL`].
pub fn app_runtime_preferences_changed_broadcast_payload_schema() -> Schema {
    object([
        ("askUserQuestionAutoResolutionEnabled", boolean()),
        ("modelIoFullRetentionEnabled", boolean().default_(false)),
    ])
    .strict()
}

/// The type inferred from [`app_runtime_preferences_changed_broadcast_payload_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRuntimePreferencesChangedBroadcastPayload {
    /// Whether ask-user-question prompts resolve automatically.
    pub ask_user_question_auto_resolution_enabled: bool,
    /// Whether model input and output are retained in full (`false` by default).
    pub model_io_full_retention_enabled: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/zcodeProtocol.test.ts.
    #[test]
    fn validates_the_dedicated_broadcast_payload() {
        assert_eq!(
            APP_RUNTIME_PREFERENCES_CHANGED_BROADCAST_CHANNEL,
            "settings:app-runtime-preferences"
        );
        let schema = app_runtime_preferences_changed_broadcast_payload_schema();
        assert_eq!(
            schema
                .parse(&json!({"askUserQuestionAutoResolutionEnabled": false}))
                .expect("default fills in"),
            json!({
                "askUserQuestionAutoResolutionEnabled": false,
                "modelIoFullRetentionEnabled": false
            })
        );
        assert!(
            schema
                .parse(&json!({"askUserQuestionAutoResolutionEnabled": false, "ignored": true}))
                .is_err()
        );
    }

    #[test]
    fn payload_and_mode_round_trip() {
        let parsed = app_runtime_preferences_changed_broadcast_payload_schema()
            .parse(&json!({
                "askUserQuestionAutoResolutionEnabled": true,
                "modelIoFullRetentionEnabled": true
            }))
            .expect("valid");
        let typed: AppRuntimePreferencesChangedBroadcastPayload =
            zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let mode = app_tool_search_mode_schema()
            .parse(&json!("local"))
            .expect("valid");
        let typed: AppToolSearchMode = zc_schema::typed::from_value(mode.clone()).expect("mode");
        assert_eq!(typed, AppToolSearchMode::Local);
        assert_eq!(serde_json::to_value(typed).expect("serializes"), mode);
    }
}
