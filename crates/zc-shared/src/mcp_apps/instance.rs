//! Port of `packages/shared/src/mcp-apps/instance.ts`: the in-memory credential the agent issues
//! to one MCP Apps page instance (the `initId` of main only serves the port handshake).

use std::fmt;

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
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

/// The token is shown as present or absent, never as its text. Every member is taken by name, so
/// that a new one stops the build until it is placed here.
impl fmt::Debug for McpAppInstance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            runtime_id,
            generation,
            app_identity,
            token,
        } = self;
        let token = if token.is_empty() {
            "absent"
        } else {
            "present"
        };
        formatter
            .debug_struct("McpAppInstance")
            .field("runtime_id", runtime_id)
            .field("generation", generation)
            .field("app_identity", app_identity)
            .field("token", &format_args!("{token}"))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::McpAppInstance;

    #[test]
    fn the_debug_text_of_an_instance_hides_its_token() {
        let secret = "invented-for-this-test";
        let app_identity = "a1".repeat(32);
        let mut instance = McpAppInstance {
            runtime_id: "runtime-one".to_string(),
            generation: 7,
            app_identity: app_identity.clone(),
            token: secret.to_string(),
        };
        let with_token = format!("{instance:?}");
        instance.token.clear();
        let without_token = format!("{instance:?}");

        // Each case is named, and no failure text holds the token.
        let cases = [
            (
                "the runtime id is shown",
                with_token.contains("runtime-one"),
            ),
            (
                "the generation is shown",
                with_token.contains("generation: 7"),
            ),
            (
                "the app identity is shown",
                with_token.contains(&app_identity),
            ),
            ("the token's text is hidden", !with_token.contains(secret)),
            (
                "a token is shown as present",
                with_token.contains("token: present"),
            ),
            (
                "an empty token is shown as absent",
                without_token.contains("token: absent"),
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, holds)| !holds)
            .map(|(name, _)| *name)
            .collect();
        assert!(failed.is_empty(), "cases that failed: {failed:?}");
    }
}
