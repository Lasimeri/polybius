//! Port of `apps/zcode-cli/packages/tui/src/app-mcp-status.ts`: the sidebar's list of MCP servers,
//! read again five seconds after each answer and ten seconds after each failure.
//!
//! Differences: the hook `useMcpSidebarStatus` is [`McpSidebarStatus`]. A reading is a
//! [`McpServersQuery`], which the host runs on a thread of its own and hands back to
//! [`McpSidebarStatus::settle`]; the timer is a time ([`McpSidebarStatus::next_refresh_ms`]) at
//! which the host calls [`McpSidebarStatus::refresh_due`].

use zc_contracts::interfaces::mcp_port::McpServerStatus;
use zc_contracts::interfaces::shared::JsRecord;

use crate::app_model::McpSidebarState;
use crate::app_workflow_seed::same_function;
use crate::types::TuiListMcpServers;

const MCP_STATUS_REFRESH_INTERVAL_MS: f64 = 5_000.0;
const MCP_STATUS_RETRY_INTERVAL_MS: f64 = 10_000.0;

/// One reading of the list.
#[derive(Clone)]
pub struct McpServersQuery {
    list_mcp_servers: TuiListMcpServers,
    serial: u64,
}

impl McpServersQuery {
    /// Asks for the servers (blocks).
    pub fn ask(&self) -> Result<JsRecord<McpServerStatus>, String> {
        (self.list_mcp_servers)()
    }
}

/// `useMcpSidebarStatus`: the state and the effect that keeps it fresh.
pub struct McpSidebarStatus {
    state: McpSidebarState,
    /// The effect's dependency at its last run.
    running_for: Option<Option<TuiListMcpServers>>,
    waiting_for: Option<u64>,
    serial: u64,
    next_refresh_ms: Option<f64>,
}

impl McpSidebarStatus {
    /// The state of the first draw: loading when there is a reader.
    pub fn new(list_mcp_servers: Option<&TuiListMcpServers>) -> McpSidebarStatus {
        McpSidebarStatus {
            state: McpSidebarState {
                loading: list_mcp_servers.is_some(),
                ..McpSidebarState::default()
            },
            running_for: None,
            waiting_for: None,
            serial: 0,
            next_refresh_ms: None,
        }
    }

    /// The hook's value.
    pub fn state(&self) -> &McpSidebarState {
        &self.state
    }

    /// When the list is to be read again.
    pub fn next_refresh_ms(&self) -> Option<f64> {
        self.next_refresh_ms
    }

    /// The screen draws with this reader: a first query at the first call and whenever it is
    /// another function than before; what the former one still answers does not count.
    pub fn update(
        &mut self,
        list_mcp_servers: Option<&TuiListMcpServers>,
    ) -> Option<McpServersQuery> {
        let same = self
            .running_for
            .as_ref()
            .is_some_and(|list| same_function(list.as_ref(), list_mcp_servers));
        if same {
            return None;
        }
        self.stop();
        self.running_for = Some(list_mcp_servers.cloned());
        if list_mcp_servers.is_none() {
            self.state = McpSidebarState::default();
            return None;
        }
        self.refresh()
    }

    /// The time is `now_ms`: a query when the timer has run out.
    pub fn refresh_due(&mut self, now_ms: f64) -> Option<McpServersQuery> {
        self.next_refresh_ms.filter(|due| *due <= now_ms)?;
        self.next_refresh_ms = None;
        self.refresh()
    }

    /// `refresh`, up to its reading. Only an empty list shows that it is loading.
    fn refresh(&mut self) -> Option<McpServersQuery> {
        let list_mcp_servers = self.running_for.clone().flatten()?;
        self.state.loading = self.state.servers.is_empty();
        self.serial += 1;
        self.waiting_for = Some(self.serial);
        Some(McpServersQuery {
            list_mcp_servers,
            serial: self.serial,
        })
    }

    /// The answer of `query` at `now_ms` (the rest of `refresh`). A failure keeps the servers
    /// there are.
    pub fn settle(
        &mut self,
        query: &McpServersQuery,
        answer: Result<JsRecord<McpServerStatus>, String>,
        now_ms: f64,
    ) {
        if self.waiting_for != Some(query.serial) {
            return;
        }
        self.waiting_for = None;
        let delay_ms = match answer {
            Ok(servers) => {
                self.state = McpSidebarState {
                    error: None,
                    loading: false,
                    servers,
                };
                MCP_STATUS_REFRESH_INTERVAL_MS
            }
            Err(message) => {
                self.state.error = Some(message);
                self.state.loading = false;
                MCP_STATUS_RETRY_INTERVAL_MS
            }
        };
        self.next_refresh_ms = Some(now_ms + delay_ms);
    }

    /// The effect's cleanup: no answer counts any more and the timer is gone.
    pub fn stop(&mut self) {
        self.waiting_for = None;
        self.next_refresh_ms = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;

    fn servers(value: Value) -> JsRecord<McpServerStatus> {
        serde_json::from_value(value).unwrap()
    }

    /// Each `ask` with the name of its reader, as the record's trace has it.
    fn log_ask(
        query: Option<McpServersQuery>,
        name: &str,
        asks: &mut Vec<McpServersQuery>,
        trace: &mut Vec<Value>,
    ) {
        if let Some(query) = query {
            trace.push(json!(["ask", name]));
            asks.push(query);
        }
    }

    #[test]
    fn the_list_is_read_again_as_recorded() {
        let rows = components_record("mcpStatus");
        assert_eq!(rows.len(), 7);
        // The answers come from the script, not from the readers.
        let first: TuiListMcpServers = Arc::new(|| Err("first".to_string()));
        let second: TuiListMcpServers = Arc::new(|| Err("second".to_string()));
        let server = json!({
            "status": "connected",
            "transport": "stdio",
            "toolCount": 2,
            "updatedAt": "2026-12-22T00:00:00.000Z"
        });
        for row in rows {
            let mut status: Option<McpSidebarStatus> = None;
            let mut current: Option<&TuiListMcpServers> = None;
            let mut name = "none";
            let mut asks: Vec<McpServersQuery> = Vec::new();
            let mut trace: Vec<Value> = Vec::new();
            let mut now = 0.0;
            for state in row["states"].as_array().unwrap() {
                let step = state["step"].as_str().unwrap();
                match step {
                    "none" => (current, name) = (None, "none"),
                    "first" => (current, name) = (Some(&first), "first"),
                    "second" => (current, name) = (Some(&second), "second"),
                    _ => {}
                }
                let status = status.get_or_insert_with(|| McpSidebarStatus::new(current));
                let answer = match step {
                    "answer" => Some(Ok(servers(json!({"near": server})))),
                    "answer old" => Some(Ok(servers(json!({"old": server})))),
                    "answer empty" => Some(Ok(servers(json!({})))),
                    "fail" => Some(Err("no list".to_string())),
                    "fail text" => Some(Err("plain".to_string())),
                    _ => None,
                };
                if let Some(answer) = answer {
                    let at = if step == "answer old" {
                        0
                    } else {
                        asks.len() - 1
                    };
                    status.settle(&asks.remove(at), answer, now);
                    if let Some(due) = status.next_refresh_ms() {
                        trace.push(json!(["timer", (due - now) as u64]));
                    }
                }
                if step == "timer" {
                    now = status.next_refresh_ms().unwrap();
                    assert!(status.refresh_due(now - 1.0).is_none());
                    log_ask(status.refresh_due(now), name, &mut asks, &mut trace);
                }
                let had_timer = status.next_refresh_ms().is_some();
                let query = if step == "stop" {
                    status.stop();
                    None
                } else {
                    status.update(current)
                };
                if had_timer && status.next_refresh_ms().is_none() {
                    trace.push(json!("clear"));
                }
                log_ask(query, name, &mut asks, &mut trace);
                assert_eq!(json!(status.state()), state["state"], "{step} of {row}");
            }
            assert_eq!(json!(trace), row["trace"], "{row}");
            let timers = u64::from(status.unwrap().next_refresh_ms().is_some());
            assert_eq!(row["timers"], timers, "{row}");
        }
    }
}
