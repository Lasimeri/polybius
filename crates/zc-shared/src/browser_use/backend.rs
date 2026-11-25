//! Port of `packages/shared/src/browser-use/backend.ts`: the descriptions of browser backends
//! and the discovery and session contexts of backend requests.
//!
//! The records `apiSupportOverrides` and `metadata` are `BTreeMap`s (looked up by key; their
//! order is not shown anywhere).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, number, object, record, string};

use super::commands::{BrowserClientMode, browser_client_mode_schema};

/// The browser backend family. Playwright is a capability layer on a tab, not a backend.
pub fn browser_backend_type_schema() -> Schema {
    enum_(&["iab", "extension", "cdp"])
}

/// The type inferred from [`browser_backend_type_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserBackendType {
    /// `"iab"`
    Iab,
    /// `"extension"`
    Extension,
    /// `"cdp"`
    Cdp,
}

/// The stable description of one browser or tab capability.
pub fn browser_capability_descriptor_schema() -> Schema {
    object([
        ("id", string().trim().min(1)),
        ("description", string().trim().min(1)),
    ])
    .strict()
}

/// The type inferred from [`browser_capability_descriptor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserCapabilityDescriptor {
    /// The capability id.
    pub id: String,
    /// What it does.
    pub description: String,
}

/// The runtime description of a reachable browser backend.
///
/// id is the connection identity; one type may have several instances at once. Only backends
/// that completed the handshake and are really usable may appear in discovery results.
pub fn browser_backend_descriptor_schema() -> Schema {
    object([
        ("id", string().trim().min(1)),
        // The connection generation of the same runtime id; objects of an old generation must
        // never drift onto a new connection by themselves.
        ("generation", number().int().nonnegative().default_(0)),
        ("type", browser_backend_type_schema()),
        ("name", string().trim().min(1)),
        (
            "capabilities",
            object([
                (
                    "browser",
                    array(browser_capability_descriptor_schema()).optional(),
                ),
                (
                    "tab",
                    array(browser_capability_descriptor_schema()).optional(),
                ),
            ])
            .strict(),
        ),
        (
            "apiSupportOverrides",
            record(string(), boolean()).optional(),
        ),
        // metadata only allows non-sensitive strings; credentials must never mix into discovery.
        ("metadata", record(string(), string()).optional()),
    ])
    .strict()
}

/// The capabilities of a backend.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserBackendCapabilities {
    /// Browser-level capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<Vec<BrowserCapabilityDescriptor>>,
    /// Tab-level capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<Vec<BrowserCapabilityDescriptor>>,
}

/// The type inferred from [`browser_backend_descriptor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserBackendDescriptor {
    /// The connection identity.
    pub id: String,
    /// The connection generation (0 by default).
    pub generation: u64,
    /// The backend family.
    #[serde(rename = "type")]
    pub type_: BrowserBackendType,
    /// The display name.
    pub name: String,
    /// The capabilities.
    pub capabilities: BrowserBackendCapabilities,
    /// API support overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_support_overrides: Option<BTreeMap<String, bool>>,
    /// Non-sensitive metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<BTreeMap<String, String>>,
}

/// A backend request uses a live session or a cached session context.
pub fn browser_session_context_kind_schema() -> Schema {
    enum_(&["live", "cached"])
}

/// The type inferred from [`browser_session_context_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserSessionContextKind {
    /// `"live"`
    Live,
    /// `"cached"`
    Cached,
}

/// The complete isolation context of discovery. workspaceKey isolates identity; workspacePath
/// is only for path semantics.
pub fn browser_discovery_context_schema() -> Schema {
    object([
        ("requestId", string().trim().min(1)),
        ("workspaceKey", string().trim().min(1)),
        ("workspacePath", string().trim().min(1)),
        ("workspaceIdentity", string().trim().min(1).optional()),
        ("remoteSessionId", string().trim().min(1).optional()),
        ("sessionId", string().trim().min(1)),
        ("turnId", string().trim().min(1).optional()),
        ("clientMode", browser_client_mode_schema()),
        ("sessionContext", browser_session_context_kind_schema()),
    ])
    .strict()
}

/// The type inferred from [`browser_discovery_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDiscoveryContext {
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The client mode.
    pub client_mode: BrowserClientMode,
    /// Live or cached session.
    pub session_context: BrowserSessionContextKind,
}

/// Executing a command adds the exact runtime browser identity to the discovery context.
pub fn browser_session_context_schema() -> Schema {
    browser_discovery_context_schema()
        .extend([
            ("browserId", string().trim().min(1)),
            ("browserGeneration", number().int().nonnegative()),
        ])
        .strict()
}

/// The type inferred from [`browser_session_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSessionContext {
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The client mode.
    pub client_mode: BrowserClientMode,
    /// Live or cached session.
    pub session_context: BrowserSessionContextKind,
    /// The runtime browser.
    pub browser_id: String,
    /// The runtime browser generation.
    pub browser_generation: u64,
}

/// The discovery result wrapper of ZCode Protocol; the port layer unwraps it and returns the
/// browsers.
pub fn browser_backend_list_result_schema() -> Schema {
    object([("browsers", array(browser_backend_descriptor_schema()))]).strict()
}

/// The type inferred from [`browser_backend_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserBackendListResult {
    /// The browsers.
    pub browsers: Vec<BrowserBackendDescriptor>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn descriptor_defaults_the_generation_and_round_trips() {
        let value = json!({"browsers": [{
            "id": "iab-1", "type": "iab", "name": "Built-in",
            "capabilities": {"tab": [{"id": "screenshot", "description": "Capture"}]},
            "metadata": {"a": "b"}
        }]});
        let parsed = browser_backend_list_result_schema()
            .parse(&value)
            .expect("valid");
        assert_eq!(parsed["browsers"][0]["generation"], json!(0));
        let typed: BrowserBackendListResult =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    #[test]
    fn session_context_extends_discovery() {
        let value = json!({
            "requestId": "r", "workspaceKey": "k", "workspacePath": "/w", "sessionId": "s",
            "clientMode": "desktop-continuous", "sessionContext": "cached",
            "browserId": "b", "browserGeneration": 2
        });
        let parsed = browser_session_context_schema()
            .parse(&value)
            .expect("valid");
        let typed: BrowserSessionContext =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut discovery = value.clone();
        if let Some(object) = discovery.as_object_mut() {
            object.remove("browserId");
            object.remove("browserGeneration");
        }
        assert!(
            browser_discovery_context_schema()
                .safe_parse(&discovery)
                .success
        );
        assert!(
            !browser_discovery_context_schema()
                .safe_parse(&value)
                .success
        );
    }
}
