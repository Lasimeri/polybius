//! Port of `packages/shared/src/zcode-protocol-v4/cuaPermission.ts`: the macOS permission state of
//! computer use and its observation event.
//!
//! Differences from the TypeScript:
//! - `schemaVersion: z.literal(1)` is a `u64` (the schema still accepts only `1`);
//!   `platform: z.literal("darwin")` is the one-variant enum [`CuaRequestAccessPlatform`].
//! - Inline `z.enum` fields are the named enums `CuaRequestAccessStatusAccessibility` and
//!   `CuaRequestAccessStatusScreenRecording`.
//! - `occurredAt` is a protocol `Timestamp` (`f64`) written the JavaScript way.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_, literal, number, object, string};

use super::core::{Timestamp, timestamp_schema};
use crate::cua_accessibility_settings::CuaPermissionKind;
use crate::zcode_task_types_core::{js_number, literal_tag};

literal_tag!(
    /// The platform `"darwin"`: computer-use permissions exist on macOS only.
    CuaRequestAccessPlatform => "darwin"
);

/// The macOS permission state of computer use.
pub fn cua_request_access_status_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("platform", literal("darwin")),
        ("grantOwner", string().min(1)),
        ("accessibility", enum_(&["granted", "stale", "denied"])),
        ("screenRecording", enum_(&["granted", "denied", "unknown"])),
    ])
    .strict()
}

/// The accessibility permission state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CuaRequestAccessStatusAccessibility {
    /// Granted.
    Granted,
    /// Granted before but no longer valid.
    Stale,
    /// Denied.
    Denied,
}

/// The screen recording permission state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CuaRequestAccessStatusScreenRecording {
    /// Granted.
    Granted,
    /// Denied.
    Denied,
    /// Not known.
    Unknown,
}

/// The type inferred from [`cua_request_access_status_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaRequestAccessStatus {
    /// Always `1`.
    pub schema_version: u64,
    /// Always `"darwin"`.
    pub platform: CuaRequestAccessPlatform,
    /// The app that owns the grant.
    pub grant_owner: String,
    /// The accessibility permission.
    pub accessibility: CuaRequestAccessStatusAccessibility,
    /// The screen recording permission.
    pub screen_recording: CuaRequestAccessStatusScreenRecording,
}

/// The permissions still missing for `status`: accessibility when it is denied or stale, screen
/// recording when it is denied.
pub fn required_cua_permissions_for_request_access_status(
    status: &CuaRequestAccessStatus,
) -> Vec<CuaPermissionKind> {
    let mut required = Vec::new();
    if matches!(
        status.accessibility,
        CuaRequestAccessStatusAccessibility::Denied | CuaRequestAccessStatusAccessibility::Stale
    ) {
        required.push(CuaPermissionKind::Accessibility);
    }
    if status.screen_recording == CuaRequestAccessStatusScreenRecording::Denied {
        required.push(CuaPermissionKind::ScreenRecording);
    }
    required
}

/// An observation of the permission state during a tool call.
pub fn cua_permission_observation_schema() -> Schema {
    object([
        ("schemaVersion", literal(1)),
        ("eventId", string().min(1)),
        ("eventSeq", number().int().nonnegative()),
        ("occurredAt", timestamp_schema()),
        ("sessionId", string().min(1)),
        ("turnId", string().min(1).optional()),
        ("toolCallId", string().min(1)),
        ("permissionStatus", cua_request_access_status_schema()),
    ])
    .strict()
}

/// The type inferred from [`cua_permission_observation_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaPermissionObservation {
    /// Always `1`.
    pub schema_version: u64,
    /// The event id.
    pub event_id: String,
    /// The event sequence.
    pub event_seq: u64,
    /// When the state was observed.
    #[serde(with = "js_number")]
    pub occurred_at: Timestamp,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The tool call.
    pub tool_call_id: String,
    /// The observed state.
    pub permission_status: CuaRequestAccessStatus,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn status(accessibility: &str, screen_recording: &str) -> Value {
        json!({
            "schemaVersion": 1,
            "platform": "darwin",
            "grantOwner": "Z Code",
            "accessibility": accessibility,
            "screenRecording": screen_recording
        })
    }

    fn typed_status(accessibility: &str, screen_recording: &str) -> CuaRequestAccessStatus {
        let sample = status(accessibility, screen_recording);
        let parsed = cua_request_access_status_schema()
            .parse(&sample)
            .expect("valid");
        assert_eq!(parsed, sample);
        zc_schema::typed::from_value(parsed).expect("typed")
    }

    #[test]
    fn the_required_permissions_follow_the_states() {
        let cases = [
            ("granted", "granted", vec![]),
            ("granted", "unknown", vec![]),
            ("stale", "granted", vec![CuaPermissionKind::Accessibility]),
            ("denied", "granted", vec![CuaPermissionKind::Accessibility]),
            (
                "granted",
                "denied",
                vec![CuaPermissionKind::ScreenRecording],
            ),
            (
                "denied",
                "denied",
                vec![
                    CuaPermissionKind::Accessibility,
                    CuaPermissionKind::ScreenRecording,
                ],
            ),
            (
                "stale",
                "denied",
                vec![
                    CuaPermissionKind::Accessibility,
                    CuaPermissionKind::ScreenRecording,
                ],
            ),
        ];
        for (accessibility, screen_recording, expected) in cases {
            let typed = typed_status(accessibility, screen_recording);
            assert_eq!(
                required_cua_permissions_for_request_access_status(&typed),
                expected,
                "{accessibility} {screen_recording}"
            );
        }
    }

    #[test]
    fn the_status_is_strict() {
        let schema = cua_request_access_status_schema();
        let mut extra = status("granted", "granted");
        extra["extra"] = json!(true);
        assert!(!schema.safe_parse(&extra).success);
        let mut linux = status("granted", "granted");
        linux["platform"] = json!("linux");
        assert!(!schema.safe_parse(&linux).success);
        let mut version = status("granted", "granted");
        version["schemaVersion"] = json!(2);
        assert!(!schema.safe_parse(&version).success);
        assert!(!schema.safe_parse(&status("allowed", "granted")).success);
        let mut owner = status("granted", "granted");
        owner["grantOwner"] = json!("");
        assert!(!schema.safe_parse(&owner).success);
    }

    #[test]
    fn the_observation_round_trips_with_a_whole_number_timestamp() {
        let sample = json!({
            "schemaVersion": 1,
            "eventId": "e1",
            "eventSeq": 7,
            "occurredAt": 1_700_000_000_000_i64,
            "sessionId": "s1",
            "turnId": "t1",
            "toolCallId": "c1",
            "permissionStatus": status("stale", "unknown")
        });
        let parsed = cua_permission_observation_schema()
            .parse(&sample)
            .expect("valid");
        assert_eq!(parsed, sample);
        let typed: CuaPermissionObservation = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&sample)
        );
        let mut negative = sample.clone();
        negative["eventSeq"] = json!(-1);
        assert!(
            !cua_permission_observation_schema()
                .safe_parse(&negative)
                .success
        );
    }
}
