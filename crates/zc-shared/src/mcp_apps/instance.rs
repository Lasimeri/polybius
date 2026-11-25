//! Port of `packages/shared/src/mcp-apps/instance.ts`: the in-memory credential the agent issues
//! to one MCP Apps page instance (the `initId` of main only serves the port handshake).

use serde::{Deserialize, Serialize};
use zc_regex::JsRegex;
use zc_schema::{Schema, number, object, string};

/// The in-memory credential issued by the agent; the `initId` of main is only used for the port
/// handshake.
pub fn mcp_app_instance_schema() -> Schema {
    object([
        ("runtimeId", string().min(1)),
        ("generation", number().int().positive()),
        ("appIdentity", string().regex(app_identity_pattern())),
        ("token", string().min(1)),
    ])
    .strict()
}

/// `/^[a-f0-9]{64}$/`: the app identity is a lower-case SHA-256 hex digest.
fn app_identity_pattern() -> JsRegex {
    JsRegex::new("^[a-f0-9]{64}$", "").expect("the app identity pattern is a valid expression")
}

/// The type inferred from [`mcp_app_instance_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpAppInstance {
    /// The runtime that issued the credential.
    pub runtime_id: String,
    /// The generation of the runtime connection (a positive integer).
    pub generation: u64,
    /// The lower-case hex digest that identifies the app.
    pub app_identity: String,
    /// The secret of the instance.
    pub token: String,
}
