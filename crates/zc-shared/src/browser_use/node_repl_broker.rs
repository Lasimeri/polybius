//! Port of `packages/shared/src/browser-use/nodeReplBroker.ts`: the protocol between the node_repl
//! browser broker and its clients.
//!
//! The request union keeps the TypeScript key order (`op` comes after the base fields), so its
//! members are structs dispatched on `op`; the response union is discriminated by the boolean
//! `ok` (an untagged enum over the literal `true` / `false` types of the protocol module).

use serde::{Deserialize, Serialize};
use zc_schema::Schema;
use zc_schema::schema::{array, discriminated_union, enum_, literal, number, object, string};

use super::backend::{BrowserBackendDescriptor, browser_backend_descriptor_schema};
use super::commands::{BrowserCommand, browser_command_schema};
use super::result::{BrowserCommandResult, browser_command_result_schema};
use crate::zcode_protocol::index::{False, True};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// The environment variable of the broker socket.
pub const NODE_REPL_BROWSER_BROKER_SOCKET_ENV: &str = "ZCODE_NODE_REPL_BROWSER_BROKER_SOCKET";
/// The environment variable of the broker token.
pub const NODE_REPL_BROWSER_BROKER_TOKEN_ENV: &str = "ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN";

fn request_base() -> Schema {
    object([
        ("id", string().uuid()),
        ("runtimeScope", enum_(&["main", "subagent"])),
        ("token", string().min(32)),
        ("sessionId", string().trim().min(1)),
        ("turnId", string().trim().min(1).optional()),
        (
            "trace",
            object([
                ("traceId", string().trim().min(1)),
                ("spanId", string().trim().min(1).optional()),
                ("parentSpanId", string().trim().min(1).optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
}

/// A broker request.
pub fn node_repl_browser_broker_request_schema() -> Schema {
    discriminated_union(
        "op",
        vec![
            request_base().extend([("op", literal("list"))]).strict(),
            request_base()
                .extend([
                    ("op", literal("execute")),
                    ("browserId", string().trim().min(1)),
                    ("browserGeneration", number().int().nonnegative()),
                    ("command", browser_command_schema()),
                ])
                .strict(),
        ],
    )
}

/// The runtime a request comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeReplRuntimeScope {
    /// `"main"`
    Main,
    /// `"subagent"`
    Subagent,
}

/// The trace context of a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeReplBrowserBrokerTrace {
    /// The trace id.
    pub trace_id: String,
    /// The span id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The parent span id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
}

literal_tag!(
    /// The op of [`NodeReplBrowserBrokerListRequest`].
    NodeReplBrowserBrokerListOp => "list"
);
literal_tag!(
    /// The op of [`NodeReplBrowserBrokerExecuteRequest`].
    NodeReplBrowserBrokerExecuteOp => "execute"
);

/// Lists the browsers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeReplBrowserBrokerListRequest {
    /// The request id (a UUID).
    pub id: String,
    /// The runtime.
    pub runtime_scope: NodeReplRuntimeScope,
    /// The broker token.
    pub token: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The trace context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<NodeReplBrowserBrokerTrace>,
    /// Always `"list"`.
    pub op: NodeReplBrowserBrokerListOp,
}

/// Runs a browser command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NodeReplBrowserBrokerExecuteRequest {
    /// The request id (a UUID).
    pub id: String,
    /// The runtime.
    pub runtime_scope: NodeReplRuntimeScope,
    /// The broker token.
    pub token: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The trace context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<NodeReplBrowserBrokerTrace>,
    /// Always `"execute"`.
    pub op: NodeReplBrowserBrokerExecuteOp,
    /// The browser.
    pub browser_id: String,
    /// The browser generation.
    pub browser_generation: u64,
    /// The command.
    pub command: BrowserCommand,
}

tagged_union!(
    /// The type of [`node_repl_browser_broker_request_schema`].
    pub enum NodeReplBrowserBrokerRequest("op") {
        /// List the browsers.
        List(NodeReplBrowserBrokerListRequest) = "list",
        /// Run a command.
        Execute(Box<NodeReplBrowserBrokerExecuteRequest>) = "execute",
    }
);

/// A broker response.
pub fn node_repl_browser_broker_response_schema() -> Schema {
    discriminated_union(
        "ok",
        vec![
            object([
                ("id", string().uuid()),
                ("ok", literal(true)),
                (
                    "browsers",
                    array(browser_backend_descriptor_schema()).optional(),
                ),
                ("result", browser_command_result_schema().optional()),
            ])
            .strict(),
            object([
                ("id", string().uuid()),
                ("ok", literal(false)),
                ("error", string().min(1)),
            ])
            .strict(),
        ],
    )
}

/// A successful response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeReplBrowserBrokerSuccess {
    /// The request id.
    pub id: String,
    /// Always `true`.
    pub ok: True,
    /// The browsers of a list request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browsers: Option<Vec<BrowserBackendDescriptor>>,
    /// The result of an execute request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<BrowserCommandResult>,
}

/// A failed response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeReplBrowserBrokerFailure {
    /// The request id.
    pub id: String,
    /// Always `false`.
    pub ok: False,
    /// The error text.
    pub error: String,
}

/// The type of [`node_repl_browser_broker_response_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NodeReplBrowserBrokerResponse {
    /// `ok: true`
    Success(Box<NodeReplBrowserBrokerSuccess>),
    /// `ok: false`
    Failure(NodeReplBrowserBrokerFailure),
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn requests_and_responses_round_trip() {
        let list = json!({"id": "123e4567-e89b-42d3-a456-426614174000", "runtimeScope": "main",
            "token": "t".repeat(32), "sessionId": "s", "op": "list"});
        let parsed = node_repl_browser_broker_request_schema()
            .parse(&list)
            .expect("accepted");
        let typed: NodeReplBrowserBrokerRequest =
            zc_schema::typed::from_value(parsed).expect("typed");
        assert!(matches!(typed, NodeReplBrowserBrokerRequest::List(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), list);
        let mut short = list;
        short["token"] = json!("short");
        assert!(
            !node_repl_browser_broker_request_schema()
                .safe_parse(&short)
                .success
        );
        let failure = json!({"id": "123e4567-e89b-42d3-a456-426614174000", "ok": false,
            "error": "no browser"});
        assert!(
            node_repl_browser_broker_response_schema()
                .safe_parse(&failure)
                .success
        );
        let typed: NodeReplBrowserBrokerResponse =
            serde_json::from_value(failure.clone()).expect("typed");
        assert!(matches!(typed, NodeReplBrowserBrokerResponse::Failure(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), failure);
    }
}
