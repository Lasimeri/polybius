//! Port of `packages/zcode-cua/request-access-contract.js` (with the types of
//! `request-access-contract.d.ts`): the Computer Use access request status contract.
//!
//! Computer Use is a placeholder in this build, exactly as in the TypeScript package: the
//! status schema rejects every input with "Computer Use is not available in this build.".
//!
//! Differences from the TypeScript: `cuaRequestAccessStatusSchema` is an object with a
//! `safeParse` method there (not a zod schema, in spite of its name); here it is the unit struct
//! `CuaRequestAccessStatusSchema`, obtained from `cua_request_access_status_schema()`, and
//! `safe_parse` returns a `Result` instead of the `{ success, data | error }` object.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `_meta` key under which a tool result carries its access request status.
pub const CUA_REQUEST_ACCESS_STATUS_META_KEY: &str = "zcode.cua/request-access-status-v1";

/// The message of every failed parse.
pub const CUA_UNAVAILABLE_MESSAGE: &str = "Computer Use is not available in this build.";

/// The platform of an access request (`"darwin"` is the only one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CuaPlatform {
    /// macOS.
    #[serde(rename = "darwin")]
    Darwin,
}

/// The state of the accessibility permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CuaAccessibility {
    /// Granted.
    Granted,
    /// Granted before, but the grant no longer matches the program.
    Stale,
    /// Denied.
    Denied,
}

/// The state of the screen recording permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CuaScreenRecording {
    /// Not known.
    Unknown,
    /// Granted.
    Granted,
    /// Denied.
    Denied,
}

/// The status of an access request (`CuaRequestAccessStatus`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaRequestAccessStatus {
    /// The version of this record; always 1.
    pub schema_version: u8,
    /// The platform the permissions belong to.
    pub platform: CuaPlatform,
    /// Who owns the grant.
    pub grant_owner: String,
    /// The accessibility permission.
    pub accessibility: CuaAccessibility,
    /// The screen recording permission.
    pub screen_recording: CuaScreenRecording,
}

/// The error of a failed parse: Computer Use is not available in this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CuaUnavailableError;

impl fmt::Display for CuaUnavailableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(CUA_UNAVAILABLE_MESSAGE)
    }
}

impl std::error::Error for CuaUnavailableError {}

/// The placeholder schema of the access request status (`CuaRequestAccessStatusSchema`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CuaRequestAccessStatusSchema;

impl CuaRequestAccessStatusSchema {
    /// Parses `input`. Always fails in this build, whatever the input is.
    pub fn safe_parse(
        &self,
        _input: &Value,
    ) -> Result<CuaRequestAccessStatus, CuaUnavailableError> {
        Err(CuaUnavailableError)
    }
}

/// The access request status schema (`cuaRequestAccessStatusSchema`).
pub fn cua_request_access_status_schema() -> CuaRequestAccessStatusSchema {
    CuaRequestAccessStatusSchema
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_meta_key_matches_the_package() {
        assert_eq!(
            CUA_REQUEST_ACCESS_STATUS_META_KEY,
            "zcode.cua/request-access-status-v1"
        );
    }

    #[test]
    fn the_schema_rejects_every_input_with_the_placeholder_message() {
        let schema = cua_request_access_status_schema();
        let valid = json!({
            "schemaVersion": 1,
            "platform": "darwin",
            "grantOwner": "owner",
            "accessibility": "granted",
            "screenRecording": "unknown"
        });
        for input in [valid, json!(null), json!({}), json!("granted"), json!([1])] {
            let error = schema.safe_parse(&input).err();
            assert_eq!(
                error.map(|e| e.to_string()).as_deref(),
                Some("Computer Use is not available in this build.")
            );
        }
    }

    #[test]
    fn the_status_shape_uses_the_wire_names() {
        let status = CuaRequestAccessStatus {
            schema_version: 1,
            platform: CuaPlatform::Darwin,
            grant_owner: "owner".into(),
            accessibility: CuaAccessibility::Stale,
            screen_recording: CuaScreenRecording::Unknown,
        };
        let value = serde_json::to_value(&status).unwrap_or(Value::Null);
        assert_eq!(
            value,
            json!({
                "schemaVersion": 1,
                "platform": "darwin",
                "grantOwner": "owner",
                "accessibility": "stale",
                "screenRecording": "unknown"
            })
        );
        assert_eq!(
            serde_json::to_string(&status)
                .ok()
                .map(|s| s.starts_with("{\"schemaVersion\":1,\"platform\"")),
            Some(true)
        );
        assert_eq!(
            serde_json::from_value::<CuaRequestAccessStatus>(value).ok(),
            Some(status)
        );
        assert!(serde_json::from_value::<CuaAccessibility>(json!("unknown")).is_err());
        assert!(serde_json::from_value::<CuaScreenRecording>(json!("stale")).is_err());
    }
}
