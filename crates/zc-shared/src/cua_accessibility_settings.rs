//! Port of `packages/shared/src/cuaAccessibilitySettings.ts`: the IPC shapes of the computer-use
//! permission onboarding.

use serde::{Deserialize, Serialize};

/// A system permission computer use needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CuaPermissionKind {
    /// `"accessibility"`
    Accessibility,
    /// `"screen_recording"`
    ScreenRecording,
}

/// The options of opening the permission onboarding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenCuaPermissionOnboardingOptions {
    /// An opaque id the renderer creates for this call; closing that permission surface cancels
    /// only this participant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// The permission to show first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_permission: Option<CuaPermissionKind>,
    /// The permissions the current fresh state confirms are still missing; main opens the
    /// settings page of each in turn and waits for the app to come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_permissions: Option<Vec<CuaPermissionKind>>,
}

/// The result of the permission onboarding.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaAccessibilitySettingsResult {
    /// Whether the onboarding succeeded.
    pub success: bool,
    /// Whether the user canceled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canceled: Option<bool>,
    /// The onboarding session id of main; concurrent windows of the same helper identity share
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// True only after every staged settings page has seen some ZCode window come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned_from_settings: Option<bool>,
    /// Several windows can join the same onboarding session of main. Each independent renderer
    /// and host gets `true` from exactly one call and restarts the helper of that host; repeated
    /// calls of the same renderer get `false`. A single global window cannot be chosen, because
    /// every window has its own host and helper, and every process started before the grant has
    /// to recover on its own. `undefined` is the shape of older main processes and is treated as
    /// the owner of a single window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart_helper_after_return: Option<bool>,
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The result of warming up the permission drag (the shape the renderer sees).
///
/// `helperBundleFingerprint` is deliberately **not** declared here: it is the synchronous TOCTOU
/// evidence of the in-memory cache of the main process (compared before dragstart to show the
/// bytes did not change since the signature check). Exposing it to the renderer across IPC is
/// useless and widens the attack surface. Main has a separate
/// `PrepareCuaHelperPermissionDragMainResult` that carries the field, and the IPC handler strips
/// it explicitly before returning.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareCuaHelperPermissionDragResult {
    /// Whether the warm-up succeeded.
    pub success: bool,
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The path of the helper app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper_app_path: Option<String>,
    /// The display name of the helper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper_display_name: Option<String>,
    /// The bundle id of the helper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper_bundle_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn shapes_round_trip() {
        let options = json!({
            "operationId": "op",
            "initialPermission": "screen_recording",
            "requiredPermissions": ["accessibility", "screen_recording"]
        });
        let typed: OpenCuaPermissionOnboardingOptions =
            serde_json::from_value(options.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), options);
        let result = json!({"success": true, "sessionId": "s", "restartHelperAfterReturn": false});
        let typed: CuaAccessibilitySettingsResult =
            serde_json::from_value(result.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&result)
        );
    }
}
