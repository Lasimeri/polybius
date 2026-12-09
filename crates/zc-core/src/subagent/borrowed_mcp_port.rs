//! Port of `apps/zcode-cli/packages/core/src/subagent/borrowed-mcp-port.ts` (71 lines).
//!
//! A subagent borrows its parent's MCP adapter: it sees the parent's startup snapshot cut to
//! its scope (minus denied servers, minus tools of servers that are not connected), may call
//! tools of the visible connected servers only, and can never change the parent's connection
//! lifecycle. Closing the borrowed port does not close the parent's.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use zc_contracts::interfaces::mcp_port::{
    McpCallToolOptions, McpCallToolRequest, McpConnectOptions, McpConnectionSnapshot, McpPort,
    McpServerConfig, McpServerStatus, McpServerStatusKind, McpToolCallResult, McpToolDescriptor,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_rt::CancelToken;

use super::computer_use_policy::SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE;

/// `BorrowedSubagentMcpAccess`.
#[derive(Clone)]
pub struct BorrowedSubagentMcpAccess {
    /// `port`.
    pub port: Arc<dyn McpPort>,
    /// `snapshot`.
    pub snapshot: McpConnectionSnapshot,
}

/// The port object of the original's returned literal.
struct BorrowedSubagentMcpPort {
    parent_port: Arc<dyn McpPort>,
    denied_server_names: BTreeSet<String>,
    connected_server_names: HashSet<String>,
    snapshot: McpConnectionSnapshot,
}

/// `rejectLifecycleMutation`: the child borrows the parent adapter and does not own the MCP
/// connection lifecycle.
fn reject_lifecycle_mutation() -> PortError {
    PortError::failed("Subagent MCP port cannot mutate parent connection lifecycle")
}

impl McpPort for BorrowedSubagentMcpPort {
    fn connect_configured_servers(
        &self,
        _servers: &[(String, McpServerConfig)],
        _options: &McpConnectOptions,
        _cancel: &CancelToken,
    ) -> Result<McpConnectionSnapshot, PortError> {
        Err(reject_lifecycle_mutation())
    }

    fn connect_server(
        &self,
        _name: &str,
        _config: &McpServerConfig,
        _options: &McpConnectOptions,
        _cancel: &CancelToken,
    ) -> Result<McpServerStatus, PortError> {
        Err(reject_lifecycle_mutation())
    }

    fn disconnect_server(&self, _name: &str) -> Result<Option<McpServerStatus>, PortError> {
        Err(reject_lifecycle_mutation())
    }

    fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
        Ok(self.snapshot.statuses.clone())
    }

    fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
        Ok(self.snapshot.tools.clone())
    }

    fn call_tool(
        &self,
        request: &McpCallToolRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, PortError> {
        if self.denied_server_names.contains(&request.server_name) {
            return Err(PortError::failed(SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE));
        }
        if !self.connected_server_names.contains(&request.server_name) {
            return Err(PortError::failed(format!(
                "Subagent MCP server is outside visible scope: {}",
                request.server_name
            )));
        }
        self.parent_port.call_tool(request, options, cancel)
    }

    /// A finished child does not propagate `close` to the parent adapter.
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
}

/// `createBorrowedSubagentMcpAccess`. `denied_server_names` is the original's optional
/// `deniedServerNames` (absent and empty behave the same).
pub fn create_borrowed_subagent_mcp_access(
    parent_port: Arc<dyn McpPort>,
    parent_startup_snapshot: &McpConnectionSnapshot,
    scoped_server_names: Option<&[String]>,
    denied_server_names: Option<&BTreeSet<String>>,
) -> BorrowedSubagentMcpAccess {
    let scope: Option<HashSet<&str>> =
        scoped_server_names.map(|names| names.iter().map(String::as_str).collect());
    let denied = denied_server_names.cloned().unwrap_or_default();
    let is_in_scope = |server_name: &str| {
        scope
            .as_ref()
            .is_none_or(|scope| scope.contains(server_name))
            && !denied.contains(server_name)
    };
    let statuses: JsRecord<McpServerStatus> = parent_startup_snapshot
        .statuses
        .iter()
        .filter(|(server_name, _)| is_in_scope(server_name))
        .map(|(server_name, status)| (server_name.clone(), status.clone()))
        .collect();
    let connected_server_names: HashSet<String> = statuses
        .iter()
        .filter(|(_, status)| status.status == McpServerStatusKind::Connected)
        .map(|(server_name, _)| server_name.clone())
        .collect();
    let snapshot = McpConnectionSnapshot {
        statuses,
        tools: parent_startup_snapshot
            .tools
            .iter()
            .filter(|descriptor| {
                is_in_scope(&descriptor.server_name)
                    && connected_server_names.contains(&descriptor.server_name)
            })
            .cloned()
            .collect(),
    };
    let port = BorrowedSubagentMcpPort {
        parent_port,
        denied_server_names: denied.clone(),
        connected_server_names,
        snapshot: snapshot.clone(),
    };
    BorrowedSubagentMcpAccess {
        port: Arc::new(port),
        snapshot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct Parent {
        calls: Mutex<Vec<String>>,
    }

    impl McpPort for Parent {
        fn connect_configured_servers(
            &self,
            _: &[(String, McpServerConfig)],
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpConnectionSnapshot, PortError> {
            Err(PortError::failed("parent"))
        }
        fn connect_server(
            &self,
            _: &str,
            _: &McpServerConfig,
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpServerStatus, PortError> {
            Err(PortError::failed("parent"))
        }
        fn disconnect_server(&self, _: &str) -> Result<Option<McpServerStatus>, PortError> {
            Err(PortError::failed("parent"))
        }
        fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
            Err(PortError::failed("parent"))
        }
        fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
            Err(PortError::failed("parent"))
        }
        fn call_tool(
            &self,
            request: &McpCallToolRequest,
            _: &McpCallToolOptions,
            _: &CancelToken,
        ) -> Result<McpToolCallResult, PortError> {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.server_name.clone());
            Ok(serde_json::from_value(json!({"content": [], "isError": false})).unwrap())
        }
        fn close(&self) -> Result<(), PortError> {
            self.calls
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push("close".to_string());
            Ok(())
        }
    }

    fn parent_snapshot() -> McpConnectionSnapshot {
        let st = |status: &str| json!({"status": status, "transport": "stdio", "toolCount": 1, "updatedAt": "t"});
        let tool = |server: &str, name: &str| json!({"serverName": server, "toolName": name, "inputSchema": {}});
        serde_json::from_value(json!({
            "statuses": {"a": st("connected"), "b": st("failed"), "cua": st("connected"), "c": st("connected")},
            "tools": [tool("a", "one"), tool("b", "two"), tool("cua", "click"), tool("c", "three"), tool("z", "orphan")],
        }))
        .unwrap()
    }

    fn message(result: Result<impl Sized, PortError>) -> String {
        match result {
            Ok(_) => "ok".to_string(),
            Err(PortError::Failed { message, .. }) => message,
            Err(other) => format!("{other:?}"),
        }
    }

    fn call(port: &Arc<dyn McpPort>, server: &str) -> String {
        let request: McpCallToolRequest =
            serde_json::from_value(json!({"serverName": server, "toolName": "t"})).unwrap();
        message(port.call_tool(
            &request,
            &McpCallToolOptions::default(),
            &CancelToken::new(),
        ))
    }

    const OUTSIDE: &str = "Subagent MCP server is outside visible scope: ";

    /// Scope, denied names, expected status keys, expected tools, expected call answers.
    type Case<'a> = (
        Option<&'a [String]>,
        Option<&'a BTreeSet<String>>,
        &'a [&'a str],
        &'a [&'a str],
        [String; 4],
    );

    // Every expected value is the output of lanes/t8/step14_probe.ts.
    #[test]
    fn snapshots_and_calls_match_the_original() {
        let parent = Arc::new(Parent {
            calls: Mutex::new(Vec::new()),
        });
        let snapshot = parent_snapshot();
        let scoped = ["a", "b", "cua", "q"].map(String::from);
        let denied: BTreeSet<String> = ["cua".to_string()].into();
        let empty: [String; 0] = [];
        let cases: [Case<'_>; 3] = [
            (
                None,
                None,
                &["a", "b", "cua", "c"],
                &["a/one", "cua/click", "c/three"],
                [
                    "ok".into(),
                    format!("{OUTSIDE}b"),
                    "ok".into(),
                    format!("{OUTSIDE}z"),
                ],
            ),
            (
                Some(&scoped),
                Some(&denied),
                &["a", "b"],
                &["a/one"],
                [
                    "ok".into(),
                    format!("{OUTSIDE}b"),
                    SUBAGENT_COMPUTER_USE_UNAVAILABLE_MESSAGE.into(),
                    format!("{OUTSIDE}z"),
                ],
            ),
            (
                Some(&empty),
                None,
                &[],
                &[],
                [
                    format!("{OUTSIDE}a"),
                    format!("{OUTSIDE}b"),
                    format!("{OUTSIDE}cua"),
                    format!("{OUTSIDE}z"),
                ],
            ),
        ];
        for (scope, denied, statuses, tools, calls) in cases {
            let access =
                create_borrowed_subagent_mcp_access(parent.clone(), &snapshot, scope, denied);
            let keys: Vec<&str> = access
                .snapshot
                .statuses
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, statuses);
            let names: Vec<String> = access
                .snapshot
                .tools
                .iter()
                .map(|t| format!("{}/{}", t.server_name, t.tool_name))
                .collect();
            assert_eq!(names, tools);
            assert_eq!(access.port.list_tools().unwrap().len(), tools.len());
            let status = access.port.status().unwrap();
            assert_eq!(
                status.keys().map(String::as_str).collect::<Vec<_>>(),
                statuses
            );
            let got: Vec<String> = ["a", "b", "cua", "z"]
                .iter()
                .map(|server| call(&access.port, server))
                .collect();
            assert_eq!(got, calls);
        }

        let access = create_borrowed_subagent_mcp_access(parent.clone(), &snapshot, None, None);
        let config: McpServerConfig =
            serde_json::from_value(json!({"type": "stdio", "command": "c"})).unwrap();
        let cancel = CancelToken::new();
        let options = McpConnectOptions::default();
        let lifecycle = "Subagent MCP port cannot mutate parent connection lifecycle";
        assert_eq!(
            [
                message(
                    access
                        .port
                        .connect_configured_servers(&[], &options, &cancel)
                ),
                message(access.port.connect_server("a", &config, &options, &cancel)),
                message(access.port.disconnect_server("a")),
                message(access.port.close()),
            ],
            [lifecycle, lifecycle, lifecycle, "ok"]
        );
        assert_eq!(
            *parent.calls.lock().unwrap(),
            ["a", "cua", "a"].map(String::from)
        );
    }
}
