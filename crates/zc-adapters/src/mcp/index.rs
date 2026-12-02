//! Port of `apps/zcode-cli/packages/adapters/src/mcp/index.ts` for stage 1 of MCP on the chat
//! screen (lanes/t2/BRIEF-13.md): an [`McpPort`] over stdio servers, with the part of the MCP
//! SDK's `Client` and `Protocol` it uses (requests and their ids, responses, notifications,
//! progress tokens, `notifications/cancelled`, the `initialize` handshake, `tools/list`,
//! `tools/call`, `ping` answered for the server).
//!
//! What the adapter does as the original: servers connect in parallel; `enabled: false` is
//! `disabled` without a process; the connect and the tool listing each have the server's
//! `timeoutMs` (default 30,000) with the original's texts and failure kinds; a failed server
//! keeps its error (stderr appended, sanitized) and is not retried by itself; a crash marks the
//! server `disconnected` (`MCP server connection closed unexpectedly`) and the next call
//! reconnects once; `notifications/tools/list_changed` makes the next [`McpPort::list_tools`]
//! list that server again; disconnect and close stop each server's process tree
//! (`process_tree.rs`); connection generations keep a late answer of an old connection out.
//!
//! Differences (decisions of BRIEF-13):
//! - O3: the handshake is `initialize` only (protocol `2025-11-25`, the MCP Apps capability,
//!   `clientInfo` from [`CreateMcpAdapterOptions`]); the SDK's throwaway sibling process that
//!   asks `server/discover` first is not reproduced; every status says `protocolEra: legacy`.
//! - O8: `clientInfo` is `{"name": "polybius", "version": <crate version>}` (the caller's).
//! - Only stdio: an `http` or `sse` server is `failed` with [`UNSUPPORTED_TRANSPORT_TEXT`]
//!   (failure kind `runtime_unavailable`); OAuth, official MCP auth, elicitation, resources and
//!   their subscriptions, MCP Apps connections, telemetry and logging are not ported.
//! - A connect runs on the caller's thread; a call that finds its server `connecting` waits for
//!   it within the call's deadline. The reconnect before a call takes the server's own connect
//!   budget, not the remainder of the call's.
//! - The SDK's own request timeout of `tools/call` (`MCP error -32001: Request timed out`) and
//!   a JSON-RPC error answer (`MCP error <code>: <message>`) use the SDK 1.x texts: unverified
//!   against the SDK 2 the original bundles (the probe never reached either). Through zc-core
//!   the request timeout never wins: the executor's timer is armed first, for the same length,
//!   on the same zc-rt timer queue as the request's (timeout.rs), so the call ends with the
//!   executor's reason, sent to the server in `notifications/cancelled`, as in the original.
//! - The SDK's `resetTimeoutOnProgress: true` of `tools/call` is not ported: a progress
//!   notification does not push the request's own timeout back. Through zc-core it changes no
//!   outcome (the executor's timeout, which progress never resets, ends the call first).
//! - `tools/list` is checked against the parts of the SDK's `ListToolsResultSchema` a result
//!   can miss (`tools`, each tool's `name`, `description`, `inputSchema` with `type: "object"`);
//!   the text is the original's `Invalid result for tools/list: <zod issues>`.
//! - The environment of a server is the SDK defaults (HOME, LOGNAME, PATH, SHELL, TERM, USER of
//!   the given environment), then the given environment with the ZCode runtime keys removed
//!   (`sanitizeZCodeRuntimeEnv`), then the declaration's `env`; no runtime directory is put in
//!   front of PATH (polybius has no bundled Node) and no proxy variables are added.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::mcp_port::{
    McpCallToolOptions, McpCallToolRequest, McpConnectOptions, McpConnectionSnapshot, McpPort,
    McpProtocolEra, McpServerConfig, McpServerStatus, McpServerStatusKind, McpServerTransportType,
    McpStdioServerConfig, McpToolCallProgress, McpToolCallProgressCallback, McpToolCallResult,
    McpToolDescriptor,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_rt::{CancelReason, CancelToken, Sender, mailbox};
use zc_schema::schema::{array, literal, loose_object, record, string, unknown};
use zc_shared::mcp_apps::contract::build_mcp_apps_client_capabilities;
use zc_shared::runtime_env::{EnvRecord, sanitize_zcode_runtime_env};
use zc_shared::zcode_protocol::index::McpServerFailureKind;

use super::descriptor::normalize_mcp_tool_descriptor;
use super::stdio_transport::{
    ProcessTreeStdioClientTransport, StdioServerParameters, TransportEvent,
};
use super::timeout::{
    McpWaitError, create_mcp_deadline, remaining_mcp_deadline, remaining_mcp_deadline_ms,
};

const DEFAULT_MCP_TIMEOUT_MS: i64 = 30_000;
const MCP_STDIO_STDERR_LOG_MAX_CHARS: usize = 4_000;
const MCP_STDIO_ERROR_MESSAGE_MAX_CHARS: i64 = 512;
/// The protocol revision `initialize` asks for (the SDK's `LATEST_PROTOCOL_VERSION`).
pub const MCP_PROTOCOL_VERSION: &str = "2025-11-25";
/// The revisions a server may answer with (the SDK's `SUPPORTED_PROTOCOL_VERSIONS`).
const SUPPORTED_PROTOCOL_VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];
/// The status error of an `http` or `sse` server in stage 1.
pub const UNSUPPORTED_TRANSPORT_TEXT: &str =
    "polybius connects stdio MCP servers only; this transport is not supported yet";

/// `notifications/tools/list_changed`.
pub const MCP_NOTIFICATION_TOOLS_LIST_CHANGED: &str = "notifications/tools/list_changed";
/// `notifications/resources/updated` (not handled in stage 1).
pub const MCP_NOTIFICATION_RESOURCES_UPDATED: &str = "notifications/resources/updated";
/// `notifications/resources/list_changed` (not handled in stage 1).
pub const MCP_NOTIFICATION_RESOURCES_LIST_CHANGED: &str = "notifications/resources/list_changed";
/// `notifications/message` (not handled in stage 1).
pub const MCP_NOTIFICATION_MESSAGE: &str = "notifications/message";

/// `CreateMcpAdapterOptions` (the stdio part).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateMcpAdapterOptions {
    /// `clientInfo.name` (`zcode` when empty).
    pub client_name: String,
    /// `clientInfo.version` (`0.0.0` when empty).
    pub client_version: String,
    /// The application's environment the servers inherit (`process.env` in the original).
    pub env: EnvRecord,
    /// The directory a server without `cwd` starts in, and a relative `cwd` is resolved
    /// against.
    pub working_directory: Option<String>,
}

/// `createMcpAdapter`.
pub fn create_mcp_adapter(options: CreateMcpAdapterOptions) -> Arc<McpAdapter> {
    Arc::new_cyclic(|this| McpAdapter {
        options,
        this: this.clone(),
        inner: Mutex::new(Inner::default()),
        changed: Condvar::new(),
    })
}

/// The adapter (`NodeMcpAdapter`).
pub struct McpAdapter {
    options: CreateMcpAdapterOptions,
    this: Weak<McpAdapter>,
    inner: Mutex<Inner>,
    changed: Condvar,
}

#[derive(Default)]
struct Inner {
    records: Vec<(String, Record)>,
    generations: HashMap<String, u64>,
    revision: i64,
}

impl Inner {
    fn get(&self, name: &str) -> Option<&Record> {
        self.records
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, r)| r)
    }

    fn get_mut(&mut self, name: &str) -> Option<&mut Record> {
        self.records
            .iter_mut()
            .find(|(key, _)| key == name)
            .map(|(_, r)| r)
    }

    /// `records.set`: an existing name keeps its place.
    fn set(&mut self, name: &str, record: Record) {
        match self.get_mut(name) {
            Some(slot) => *slot = record,
            None => self.records.push((name.to_string(), record)),
        }
    }

    fn is_current(&self, name: &str, generation: u64) -> bool {
        self.generations.get(name) == Some(&generation)
    }
}

struct Record {
    config: McpServerConfig,
    status: McpServerStatus,
    tools: Vec<McpToolDescriptor>,
    client: Option<Arc<RpcClient>>,
    abort: Option<CancelToken>,
    tools_stale: bool,
}

impl Record {
    fn new(config: &McpServerConfig, status: McpServerStatus) -> Record {
        Record {
            config: config.clone(),
            status,
            tools: Vec::new(),
            client: None,
            abort: None,
            tools_stale: false,
        }
    }
}

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn transport_of(config: &McpServerConfig) -> McpServerTransportType {
    match config {
        McpServerConfig::Stdio(_) => McpServerTransportType::Stdio,
        McpServerConfig::Http(_) => McpServerTransportType::Http,
        McpServerConfig::Sse(_) => McpServerTransportType::Sse,
    }
}

fn base_of(config: &McpServerConfig) -> &zc_contracts::interfaces::mcp_port::McpServerConfigBase {
    match config {
        McpServerConfig::Stdio(stdio) => &stdio.base,
        McpServerConfig::Http(http) => &http.base,
        McpServerConfig::Sse(sse) => &sse.base,
    }
}

/// `createStatus`.
fn create_status(
    config: &McpServerConfig,
    status: McpServerStatusKind,
    error: Option<String>,
    failure_kind: Option<McpServerFailureKind>,
    tool_count: i64,
) -> McpServerStatus {
    McpServerStatus {
        status,
        transport: transport_of(config),
        tool_count,
        updated_at: zc_json::date::to_iso(wall_ms()),
        error,
        failure_kind,
        server_request_id: None,
        protocol_era: (status == McpServerStatusKind::Connected).then_some(McpProtocolEra::Legacy),
        authorization: None,
    }
}

fn wall_ms() -> i64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms()
}

/// One connect attempt of a server (what `failConnection` needs besides the failure).
#[derive(Clone, Copy)]
struct Attempt<'a> {
    name: &'a str,
    config: &'a McpServerConfig,
    generation: u64,
    stderr: &'a Mutex<String>,
}

/// Why a connect step failed.
struct ConnectFailure {
    message: String,
    timeout: bool,
}

impl From<RpcFailure> for ConnectFailure {
    fn from(failure: RpcFailure) -> Self {
        match failure {
            RpcFailure::Timeout(message) => ConnectFailure {
                message,
                timeout: true,
            },
            RpcFailure::Cancelled(reason) => ConnectFailure {
                message: cancel_reason_text(&reason),
                timeout: false,
            },
            RpcFailure::Error(message) => ConnectFailure {
                message,
                timeout: false,
            },
        }
    }
}

impl McpAdapter {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        relock(&self.inner)
    }

    /// `nextConnectionGeneration`.
    fn next_generation(&self, name: &str) -> u64 {
        let mut inner = self.lock();
        let generation = inner.generations.get(name).copied().unwrap_or(0) + 1;
        inner.generations.insert(name.to_string(), generation);
        generation
    }

    /// Updates the record of `name` and wakes the waiters.
    fn with_record<R>(&self, update: impl FnOnce(&mut Inner) -> R) -> R {
        let result = update(&mut self.lock());
        self.changed.notify_all();
        result
    }

    /// `closeRecord`: aborts a connect in progress and stops the record's server.
    fn close_record(&self, name: &str) {
        let client = {
            let mut inner = self.lock();
            let Some(record) = inner.get_mut(name) else {
                return;
            };
            if let Some(abort) = record.abort.take() {
                abort.cancel(CancelReason::Other(format!(
                    "Error: MCP server {name} connection closed"
                )));
            }
            record.client.take()
        };
        if let Some(client) = client {
            client.close();
        }
    }

    /// `openServerConnection` for a stdio server.
    fn open_server_connection(
        &self,
        name: &str,
        config: &McpServerConfig,
        stdio: &McpStdioServerConfig,
        generation: u64,
        working_directory: Option<&str>,
        abort: &CancelToken,
    ) -> McpServerStatus {
        let timeout_ms = base_of(config).timeout_ms.unwrap_or(DEFAULT_MCP_TIMEOUT_MS);
        let timeout = u64::try_from(timeout_ms).unwrap_or(0);
        let stderr = Arc::new(Mutex::new(String::new()));
        let attempt = Attempt {
            name,
            config,
            generation,
            stderr: &stderr,
        };
        let fail = |failure: ConnectFailure,
                    kind: McpServerFailureKind,
                    client: Option<Arc<RpcClient>>| {
            self.fail_connection(&attempt, failure, kind, client)
        };
        let client = match RpcClient::start(
            &self.stdio_parameters(stdio, working_directory),
            stderr.clone(),
        ) {
            Ok(client) => Arc::new(client),
            Err(message) => {
                let failure = ConnectFailure {
                    message,
                    timeout: false,
                };
                return fail(failure, McpServerFailureKind::ProcessStartFailed, None);
            }
        };
        self.with_record(|inner| {
            if inner.is_current(name, generation)
                && let Some(record) = inner.get_mut(name)
            {
                record.client = Some(client.clone());
            }
        });
        let connect_message =
            format!("MCP server {name} connection timed out after {timeout_ms}ms");
        if let Err(failure) = self.handshake(&client, timeout, &connect_message, abort) {
            return fail(
                failure,
                McpServerFailureKind::ProcessStartFailed,
                Some(client),
            );
        }
        let list_message = format!("MCP server {name} tool listing timed out after {timeout_ms}ms");
        let listed = client
            .request(
                RpcCall::waiting("tools/list", None, timeout, &list_message),
                abort,
            )
            .map_err(ConnectFailure::from)
            .and_then(|result| {
                validate_tools_list(&result).map_err(|message| ConnectFailure {
                    message,
                    timeout: false,
                })
            });
        let tools_listed = match listed {
            Ok(tools) => tools,
            Err(failure) => {
                return fail(failure, McpServerFailureKind::ToolListFailed, Some(client));
            }
        };
        let tools: Vec<McpToolDescriptor> = tools_listed
            .iter()
            .map(|tool| {
                normalize_mcp_tool_descriptor(
                    name,
                    tool,
                    base_of(config).timeout_ms,
                    false,
                    base_of(config).always_load,
                )
            })
            .collect();
        let status = create_status(
            config,
            McpServerStatusKind::Connected,
            None,
            None,
            tools.len() as i64,
        );
        let stale = self.with_record(|inner| {
            if !inner.is_current(name, generation) {
                return Some(inner.get(name).map_or(status.clone(), |r| r.status.clone()));
            }
            inner.set(
                name,
                Record {
                    client: Some(client.clone()),
                    tools,
                    ..Record::new(config, status.clone())
                },
            );
            None
        });
        if let Some(current) = stale {
            client.close();
            return current;
        }
        self.watch_client(name, generation, &client);
        status
    }

    /// `client.connect(transport)` under the connect budget: `initialize`, the version check,
    /// `notifications/initialized`.
    fn handshake(
        &self,
        client: &RpcClient,
        timeout: u64,
        timeout_message: &str,
        abort: &CancelToken,
    ) -> Result<(), ConnectFailure> {
        let deadline = create_mcp_deadline(i64::try_from(timeout).unwrap_or(i64::MAX));
        let client_name = if self.options.client_name.is_empty() {
            "zcode"
        } else {
            &self.options.client_name
        };
        let client_version = if self.options.client_version.is_empty() {
            "0.0.0"
        } else {
            &self.options.client_version
        };
        let params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": build_mcp_apps_client_capabilities(),
            "clientInfo": {"name": client_name, "version": client_version},
        });
        let result = client.request(
            RpcCall::waiting("initialize", Some(params), timeout, timeout_message),
            abort,
        )?;
        let version = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !SUPPORTED_PROTOCOL_VERSIONS.contains(&version) {
            return Err(ConnectFailure {
                message: format!("Server's protocol version is not supported: {version}"),
                timeout: false,
            });
        }
        remaining_mcp_deadline_ms(&deadline, timeout_message).map_err(|error| ConnectFailure {
            message: error.message,
            timeout: true,
        })?;
        client
            .notify("notifications/initialized", None)
            .map_err(|message| ConnectFailure {
                message,
                timeout: false,
            })
    }

    /// `client.onclose` and the `tools/list_changed` handler of a live connection.
    fn watch_client(&self, name: &str, generation: u64, client: &Arc<RpcClient>) {
        let (this, server, watched) = (self.this.clone(), name.to_string(), Arc::downgrade(client));
        client.set_on_close(Box::new(move || {
            let Some(adapter) = this.upgrade() else {
                return;
            };
            adapter.with_record(|inner| {
                if !inner.is_current(&server, generation) {
                    return;
                }
                let Some(record) = inner.get_mut(&server) else {
                    return;
                };
                let same = match (&record.client, watched.upgrade()) {
                    (Some(current), Some(closed)) => Arc::ptr_eq(current, &closed),
                    _ => false,
                };
                if !same {
                    return;
                }
                record.status = create_status(
                    &record.config,
                    McpServerStatusKind::Disconnected,
                    Some("MCP server connection closed unexpectedly".to_string()),
                    Some(McpServerFailureKind::UnexpectedDisconnect),
                    0,
                );
                let next = inner.generations.get(&server).copied().unwrap_or(0) + 1;
                inner.generations.insert(server.clone(), next);
            });
        }));
        let (this, server) = (self.this.clone(), name.to_string());
        client.set_on_tools_changed(Arc::new(move || {
            if let Some(adapter) = this.upgrade() {
                adapter.with_record(|inner| {
                    if let Some(record) = inner.get_mut(&server) {
                        record.tools_stale = true;
                    }
                    inner.revision += 1;
                });
            }
        }));
    }

    /// `failConnection`.
    fn fail_connection(
        &self,
        attempt: &Attempt<'_>,
        failure: ConnectFailure,
        fallback: McpServerFailureKind,
        client: Option<Arc<RpcClient>>,
    ) -> McpServerStatus {
        let Attempt {
            name,
            config,
            generation,
            stderr,
        } = *attempt;
        let failure_kind = if failure.timeout && fallback != McpServerFailureKind::ToolListFailed {
            McpServerFailureKind::ConnectionTimeout
        } else {
            fallback
        };
        let recent = relock(stderr).clone();
        let recent = if recent.is_empty() {
            None
        } else {
            let clean = sanitize_mcp_stdio_stderr(&recent);
            let length = zc_json::utf16::len(&clean) as i64;
            Some(zc_json::utf16::slice(
                &clean,
                (length - MCP_STDIO_STDERR_LOG_MAX_CHARS as i64).max(0),
                length,
            ))
        };
        let head = zc_json::utf16::slice(
            &sanitize_mcp_stdio_stderr(&failure.message),
            0,
            MCP_STDIO_ERROR_MESSAGE_MAX_CHARS,
        );
        let message = [Some(head), recent]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let status = create_status(
            config,
            McpServerStatusKind::Failed,
            Some(message),
            Some(failure_kind),
            0,
        );
        if let Some(client) = client {
            client.close();
        }
        self.with_record(|inner| {
            if !inner.is_current(name, generation) {
                return inner.get(name).map_or(status.clone(), |r| r.status.clone());
            }
            inner.set(name, Record::new(config, status.clone()));
            status
        })
    }

    /// The SDK's spawn parameters of a stdio declaration (`createTransport`).
    fn stdio_parameters(
        &self,
        stdio: &McpStdioServerConfig,
        working_directory: Option<&str>,
    ) -> StdioServerParameters {
        let base = working_directory
            .map(str::to_string)
            .or_else(|| self.options.working_directory.clone());
        let cwd = match (&stdio.cwd, &base) {
            (Some(cwd), Some(base)) => Some(crate::skills::roots::resolve_path(base, cwd)),
            (Some(cwd), None) => Some(cwd.clone()),
            (None, base) => base.clone(),
        };
        let mut env: Vec<(String, String)> = Vec::new();
        let mut put = |key: &str, value: &str| match env.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value.to_string(),
            None => env.push((key.to_string(), value.to_string())),
        };
        for key in ["HOME", "LOGNAME", "PATH", "SHELL", "TERM", "USER"] {
            if let Some(value) = self.options.env.get(key)
                && !value.starts_with("()")
            {
                put(key, value);
            }
        }
        for (key, value) in sanitize_zcode_runtime_env(&self.options.env) {
            put(&key, &value);
        }
        for (key, value) in stdio.env.iter().flatten() {
            if let Some(text) = value.as_str() {
                put(key, text);
            }
        }
        StdioServerParameters {
            command: stdio.command.clone(),
            args: stdio.args.clone().unwrap_or_default(),
            cwd,
            env,
        }
    }

    /// `resolveConnectedRecord`: waits out a connect in progress, reconnects a disconnected
    /// server once, and gives the live client.
    fn resolve_connected_client(
        &self,
        server: &str,
        deadline: &super::timeout::McpDeadline,
        timeout_message: &str,
        cancel: &CancelToken,
    ) -> Result<Arc<RpcClient>, PortError> {
        let mut inner = self.lock();
        while inner.get(server).map(|r| r.status.status) == Some(McpServerStatusKind::Connecting) {
            let left = remaining_mcp_deadline_ms(deadline, timeout_message)
                .map_err(|error| PortError::named("McpTimeoutError", error.message))?;
            if let Some(reason) = cancel.reason() {
                return Err(PortError::Cancelled(reason));
            }
            inner = self
                .changed
                .wait_timeout(inner, Duration::from_millis(left.min(50)))
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        let disconnected = inner
            .get(server)
            .filter(|r| r.status.status == McpServerStatusKind::Disconnected)
            .map(|r| r.config.clone());
        drop(inner);
        if let Some(config) = disconnected {
            self.connect_server(server, &config, &McpConnectOptions::default(), cancel)?;
        }
        let inner = self.lock();
        match inner.get(server) {
            Some(Record {
                client: Some(client),
                status,
                ..
            }) if status.status == McpServerStatusKind::Connected => Ok(client.clone()),
            _ => Err(PortError::failed(format!(
                "MCP server is not connected: {server}"
            ))),
        }
    }

    /// `callToolOnClient`.
    fn call_tool_on_client(
        client: &RpcClient,
        request: &McpCallToolRequest,
        time_limit: Duration,
        on_progress: Option<McpToolCallProgressCallback>,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, RpcFailure> {
        let mut params = Map::new();
        params.insert("name".into(), Value::from(request.tool_name.clone()));
        params.insert(
            "arguments".into(),
            Value::Object(request.arguments.clone().unwrap_or_default()),
        );
        if request.trace.is_some()
            || request.runtime_scope.is_some()
            || request.workspace_key.is_some()
            || request.workspace_path.is_some()
        {
            params.insert("_meta".into(), Value::Object(mcp_request_meta(request)));
        }
        let call = RpcCall {
            method: "tools/call",
            params: Some(Value::Object(params)),
            on_progress,
            time_limit,
            timeout_message: "Request timed out",
            on_timeout: RpcTimeout::Cancel,
        };
        let result = client.request(call, cancel)?;
        let is_error = result.get("isError").and_then(Value::as_bool);
        Ok(McpToolCallResult {
            content: match result.get("content") {
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .map(|block| block.as_object().cloned().unwrap_or_default())
                    .collect(),
                _ => vec![
                    json!({"type": "text", "text": ""})
                        .as_object()
                        .cloned()
                        .unwrap_or_default(),
                ],
            },
            structured_content: match result.get("structuredContent") {
                Some(value) => Maybe::Value(value.clone()),
                None => Maybe::Absent,
            },
            is_error,
            meta: result.get("_meta").and_then(Value::as_object).cloned(),
        })
    }
}

/// The digest of what a stdio declaration would run (polybius, decision O2 of BRIEF-13; no
/// counterpart in the original): SHA-256 in hex of `{"type","command","args","envKeys"
/// (sorted),"cwd"}`; `None` for other transports. A workspace server is trusted per project by
/// name and this digest, so a changed command, argument, environment key or directory asks
/// again.
pub fn stdio_declaration_digest(config: &McpServerConfig) -> Option<String> {
    let McpServerConfig::Stdio(stdio) = config else {
        return None;
    };
    let mut env_keys: Vec<&String> = stdio.env.iter().flat_map(|env| env.keys()).collect();
    env_keys.sort();
    let canonical = json!({
        "type": "stdio",
        "command": stdio.command,
        "args": stdio.args.clone().unwrap_or_default(),
        "envKeys": env_keys,
        "cwd": stdio.cwd,
    });
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        zc_json::stringify::to_string(&canonical).as_bytes(),
    );
    Some(
        digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// `mcpRequestMeta`: the request context, flat and again under `com.zcode/request-context`.
fn mcp_request_meta(request: &McpCallToolRequest) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(trace) = &request.trace {
        context.insert("trace_id".into(), Value::from(trace.trace_id.clone()));
    }
    let mut put = |key: &str, value: Option<&String>| {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            context.insert(key.to_string(), Value::from(value.clone()));
        }
    };
    let trace = request.trace.as_ref();
    put("span_id", trace.and_then(|t| t.span_id.as_ref()));
    put(
        "parent_span_id",
        trace.and_then(|t| t.parent_span_id.as_ref()),
    );
    put("session_id", trace.and_then(|t| t.session_id.as_ref()));
    put("turn_id", trace.and_then(|t| t.turn_id.as_ref()));
    let scope = request.runtime_scope.map(|scope| {
        serde_json::to_value(scope)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    });
    put("runtime_scope", scope.as_ref());
    put("workspace_path", request.workspace_path.as_ref());
    put("workspace_identity", request.workspace_identity.as_ref());
    put("workspace_key", request.workspace_key.as_ref());
    put("remote_session_id", request.remote_session_id.as_ref());
    put("client_mode", request.client_mode.as_ref());
    put("delivery_kind", request.delivery_kind.as_ref());
    if trace.and_then(|t| t.turn_id.as_ref()).is_none() {
        put("turn_id", request.turn_id.as_ref());
    }
    let mut meta = context.clone();
    meta.insert("com.zcode/request-context".into(), Value::Object(context));
    meta
}

/// The SDK's `ListToolsResultSchema` (the parts a result can miss): the tools, or the zod
/// issues as the original's error text.
fn validate_tools_list(result: &Value) -> Result<Vec<Value>, String> {
    static SCHEMA: OnceLock<zc_schema::schema::Schema> = OnceLock::new();
    let schema = SCHEMA.get_or_init(|| {
        let input_schema = loose_object([
            ("type", literal("object")),
            ("properties", record(string(), unknown()).optional()),
            ("required", array(string()).optional()),
        ]);
        let tool = loose_object([
            ("name", string()),
            ("title", string().optional()),
            ("description", string().optional()),
            ("inputSchema", input_schema),
        ]);
        loose_object([("tools", array(tool))])
    });
    schema
        .parse(result)
        .map_err(|error| format!("Invalid result for tools/list: {}", error.message()))?;
    Ok(result["tools"].as_array().cloned().unwrap_or_default())
}

impl McpPort for McpAdapter {
    fn connect_configured_servers(
        &self,
        servers: &[(String, McpServerConfig)],
        options: &McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<McpConnectionSnapshot, PortError> {
        let stale: Vec<String> = self
            .lock()
            .records
            .iter()
            .map(|(name, _)| name.clone())
            .filter(|name| !servers.iter().any(|(configured, _)| configured == name))
            .collect();
        for name in stale {
            self.disconnect_server(&name)?;
        }
        // The records keep the configured order whichever connect finishes first.
        self.with_record(|inner| {
            for (name, config) in servers {
                if inner.get(name).is_none() {
                    let connecting =
                        create_status(config, McpServerStatusKind::Connecting, None, None, 0);
                    inner.set(name, Record::new(config, connecting));
                }
            }
        });
        let jobs: Vec<&(String, McpServerConfig)> = servers.iter().collect();
        let limit = jobs.len().max(1);
        zc_rt::par::par_map(jobs, limit, |(name, config)| {
            let _ = self.connect_server(name, config, options, cancel);
        });
        Ok(McpConnectionSnapshot {
            statuses: self.status()?,
            tools: self.list_tools()?,
        })
    }

    fn connect_server(
        &self,
        name: &str,
        config: &McpServerConfig,
        options: &McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<McpServerStatus, PortError> {
        let generation = self.next_generation(name);
        self.close_record(name);
        if base_of(config).enabled == Some(false) {
            let status = create_status(config, McpServerStatusKind::Disabled, None, None, 0);
            self.with_record(|inner| inner.set(name, Record::new(config, status.clone())));
            return Ok(status);
        }
        let McpServerConfig::Stdio(stdio) = config else {
            let status = create_status(
                config,
                McpServerStatusKind::Failed,
                Some(UNSUPPORTED_TRANSPORT_TEXT.to_string()),
                Some(McpServerFailureKind::RuntimeUnavailable),
                0,
            );
            self.with_record(|inner| inner.set(name, Record::new(config, status.clone())));
            return Ok(status);
        };
        let abort = cancel.child();
        let connecting = create_status(config, McpServerStatusKind::Connecting, None, None, 0);
        self.with_record(|inner| {
            inner.set(
                name,
                Record {
                    abort: Some(abort.clone()),
                    ..Record::new(config, connecting)
                },
            );
        });
        Ok(self.open_server_connection(
            name,
            config,
            stdio,
            generation,
            options.working_directory.as_deref(),
            &abort,
        ))
    }

    fn disconnect_server(&self, name: &str) -> Result<Option<McpServerStatus>, PortError> {
        let Some(config) = self.lock().get(name).map(|r| r.config.clone()) else {
            return Ok(None);
        };
        self.next_generation(name);
        self.close_record(name);
        let status = create_status(&config, McpServerStatusKind::Disconnected, None, None, 0);
        self.with_record(|inner| inner.set(name, Record::new(&config, status.clone())));
        Ok(Some(status))
    }

    fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
        let mut statuses = JsRecord::new();
        for (name, record) in &self.lock().records {
            statuses.insert(name.clone(), record.status.clone());
        }
        Ok(statuses)
    }

    fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
        let stale: Vec<(String, Arc<RpcClient>, McpServerConfig)> = self
            .lock()
            .records
            .iter()
            .filter(|(_, r)| r.tools_stale && r.status.status == McpServerStatusKind::Connected)
            .filter_map(|(name, r)| Some((name.clone(), r.client.clone()?, r.config.clone())))
            .collect();
        for (name, client, config) in stale {
            let timeout = u64::try_from(
                base_of(&config)
                    .timeout_ms
                    .unwrap_or(DEFAULT_MCP_TIMEOUT_MS),
            )
            .unwrap_or(0);
            let listed = client
                .request(
                    RpcCall {
                        on_timeout: RpcTimeout::Cancel,
                        ..RpcCall::waiting("tools/list", None, timeout, "Request timed out")
                    },
                    &CancelToken::new(),
                )
                .ok()
                .and_then(|result| validate_tools_list(&result).ok());
            if let Some(listed) = listed {
                let tools: Vec<McpToolDescriptor> = listed
                    .iter()
                    .map(|tool| {
                        normalize_mcp_tool_descriptor(
                            &name,
                            tool,
                            base_of(&config).timeout_ms,
                            false,
                            base_of(&config).always_load,
                        )
                    })
                    .collect();
                self.with_record(|inner| {
                    if let Some(record) = inner.get_mut(&name) {
                        record.status.tool_count = tools.len() as i64;
                        record.tools = tools;
                        record.tools_stale = false;
                    }
                });
            }
        }
        Ok(self
            .lock()
            .records
            .iter()
            .flat_map(|(_, r)| r.tools.clone())
            .collect())
    }

    fn tool_list_revision(&self) -> Option<i64> {
        Some(self.lock().revision)
    }

    fn call_tool(
        &self,
        request: &McpCallToolRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, PortError> {
        let configured = self
            .lock()
            .get(&request.server_name)
            .and_then(|r| base_of(&r.config).timeout_ms);
        let timeout_ms = options
            .timeout_ms
            .or(configured)
            .unwrap_or(DEFAULT_MCP_TIMEOUT_MS);
        let deadline = create_mcp_deadline(timeout_ms);
        let timeout_message = format!(
            "MCP tool {}/{} timed out after {timeout_ms}ms",
            request.server_name, request.tool_name
        );
        let client = self.resolve_connected_client(
            &request.server_name,
            &deadline,
            &timeout_message,
            cancel,
        )?;
        let remaining = |deadline| {
            remaining_mcp_deadline(deadline, &timeout_message)
                .map_err(|error| PortError::named("McpTimeoutError", error.message))
        };
        let first = Self::call_tool_on_client(
            &client,
            request,
            remaining(&deadline)?,
            options.on_progress.clone(),
            cancel,
        );
        match first {
            Ok(result) => Ok(result),
            Err(RpcFailure::Error(message)) if message == "Not connected" => {
                let config = self
                    .lock()
                    .get(&request.server_name)
                    .map(|r| r.config.clone());
                if let Some(config) = config {
                    self.connect_server(
                        &request.server_name,
                        &config,
                        &McpConnectOptions::default(),
                        cancel,
                    )?;
                }
                let revived = self.lock().get(&request.server_name).and_then(|r| {
                    (r.status.status == McpServerStatusKind::Connected)
                        .then(|| r.client.clone())
                        .flatten()
                });
                let Some(revived) = revived else {
                    return Err(PortError::failed(message));
                };
                Self::call_tool_on_client(
                    &revived,
                    request,
                    remaining(&deadline)?,
                    options.on_progress.clone(),
                    cancel,
                )
                .map_err(RpcFailure::into_port_error)
            }
            Err(failure) => Err(failure.into_port_error()),
        }
    }

    fn close(&self) -> Result<(), PortError> {
        let names: Vec<String> = self.lock().records.iter().map(|(n, _)| n.clone()).collect();
        for name in &names {
            self.next_generation(name);
        }
        let limit = names.len().max(1);
        zc_rt::par::par_map(names, limit, |name| self.close_record(&name));
        self.with_record(|inner| inner.records.clear());
        Ok(())
    }
}

// ---- the SDK's client protocol, the part stage 1 uses ----

/// How a JSON-RPC wait ended without a result.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RpcFailure {
    /// The wait's time limit (`McpTimeoutError`, or the SDK's request timeout).
    Timeout(String),
    /// The caller's token fired.
    Cancelled(CancelReason),
    /// An error with this message.
    Error(String),
}

impl RpcFailure {
    fn into_port_error(self) -> PortError {
        match self {
            RpcFailure::Timeout(message) => PortError::failed(message),
            RpcFailure::Cancelled(reason) => PortError::Cancelled(reason),
            RpcFailure::Error(message) => PortError::failed(message),
        }
    }
}

/// What a request does when its time is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RpcTimeout {
    /// Stop waiting with the given message (`withTimeout`; the connection is closed after).
    Wait,
    /// The SDK's request timeout: `notifications/cancelled`, then `MCP error -32001: <text>`.
    Cancel,
}

/// One request: method, parameters, progress callback, time limit and what its end means.
struct RpcCall<'a> {
    method: &'a str,
    params: Option<Value>,
    on_progress: Option<McpToolCallProgressCallback>,
    time_limit: Duration,
    timeout_message: &'a str,
    on_timeout: RpcTimeout,
}

impl<'a> RpcCall<'a> {
    /// A request without progress that stops waiting at `timeout_ms` (`withTimeout`).
    fn waiting(method: &'a str, params: Option<Value>, timeout_ms: u64, message: &'a str) -> Self {
        RpcCall {
            method,
            params,
            on_progress: None,
            time_limit: Duration::from_millis(timeout_ms),
            timeout_message: message,
            on_timeout: RpcTimeout::Wait,
        }
    }
}

enum RpcReply {
    Result(Value),
    Error { code: i64, message: String },
    Closed,
}

type CloseHandler = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct RpcState {
    next_id: AtomicI64,
    closed: AtomicBool,
    pending: Mutex<HashMap<i64, Sender<RpcReply>>>,
    progress: Mutex<HashMap<i64, McpToolCallProgressCallback>>,
    on_close: Mutex<Option<CloseHandler>>,
    on_tools_changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    transport: OnceLock<Weak<ProcessTreeStdioClientTransport>>,
}

/// One connection: a transport and the protocol state over it.
struct RpcClient {
    transport: Arc<ProcessTreeStdioClientTransport>,
    state: Arc<RpcState>,
}

/// The `reason` of `notifications/cancelled` for a token's reason: the text of an explicit
/// reason (`Error: Tool execution timed out after 2000ms`), else the abort of the turn.
fn cancel_reason_text(reason: &CancelReason) -> String {
    match reason {
        CancelReason::Other(text) => text.clone(),
        _ => "AbortError: The operation was aborted.".to_string(),
    }
}

impl RpcClient {
    /// Starts the server and the protocol over it.
    fn start(
        server: &StdioServerParameters,
        stderr: Arc<Mutex<String>>,
    ) -> Result<RpcClient, String> {
        let state = Arc::new(RpcState::default());
        let listener = {
            let state = state.clone();
            Arc::new(move |event: TransportEvent| state.handle(event))
        };
        let on_stderr = Arc::new(move |text: &str| {
            let mut buffer = relock(&stderr);
            buffer.push_str(text);
            let length = zc_json::utf16::len(&buffer) as i64;
            let keep = MCP_STDIO_STDERR_LOG_MAX_CHARS as i64;
            if length > keep {
                *buffer = zc_json::utf16::slice(&buffer, length - keep, length);
            }
        });
        let transport = Arc::new(ProcessTreeStdioClientTransport::start(
            server, listener, on_stderr,
        )?);
        let _ = state.transport.set(Arc::downgrade(&transport));
        Ok(RpcClient { transport, state })
    }

    fn set_on_close(&self, handler: CloseHandler) {
        if self.state.closed.load(Ordering::SeqCst) {
            handler();
            return;
        }
        *relock(&self.state.on_close) = Some(handler);
    }

    fn set_on_tools_changed(&self, handler: Arc<dyn Fn() + Send + Sync>) {
        *relock(&self.state.on_tools_changed) = Some(handler);
    }

    /// Sends a notification.
    fn notify(&self, method: &str, params: Option<Value>) -> Result<(), String> {
        let mut message = Map::new();
        message.insert("jsonrpc".into(), Value::from("2.0"));
        message.insert("method".into(), Value::from(method));
        if let Some(params) = params {
            message.insert("params".into(), params);
        }
        self.transport.send(&Value::Object(message))
    }

    /// One request and its answer (`Protocol.request`).
    fn request(&self, call: RpcCall<'_>, cancel: &CancelToken) -> Result<Value, RpcFailure> {
        let RpcCall {
            method,
            params,
            on_progress,
            time_limit,
            timeout_message,
            on_timeout,
        } = call;
        let id = self.state.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mailbox::<RpcReply>();
        relock(&self.state.pending).insert(id, tx);
        let mut params = params;
        if let Some(callback) = on_progress {
            relock(&self.state.progress).insert(id, callback);
            if let Some(Value::Object(fields)) = params.as_mut() {
                let meta = fields
                    .entry("_meta")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(meta) = meta {
                    meta.insert("progressToken".into(), Value::from(id));
                }
            }
        }
        let mut message = Map::new();
        message.insert("method".into(), Value::from(method));
        if let Some(params) = params {
            message.insert("params".into(), params);
        }
        message.insert("jsonrpc".into(), Value::from("2.0"));
        message.insert("id".into(), Value::from(id));
        let outcome = if self.state.closed.load(Ordering::SeqCst) {
            Err(RpcFailure::Error("Not connected".to_string()))
        } else {
            match self.transport.send(&Value::Object(message)) {
                Err(error) => Err(RpcFailure::Error(error)),
                Ok(()) => self.wait(id, &rx, time_limit, timeout_message, on_timeout, cancel),
            }
        };
        relock(&self.state.pending).remove(&id);
        relock(&self.state.progress).remove(&id);
        outcome
    }

    fn wait(
        &self,
        id: i64,
        rx: &zc_rt::Mailbox<RpcReply>,
        time_limit: Duration,
        timeout_message: &str,
        on_timeout: RpcTimeout,
        cancel: &CancelToken,
    ) -> Result<Value, RpcFailure> {
        match super::timeout::with_time_limit(rx, time_limit, timeout_message, cancel) {
            Ok(RpcReply::Result(result)) => Ok(result),
            Ok(RpcReply::Error { code, message }) => {
                Err(RpcFailure::Error(format!("MCP error {code}: {message}")))
            }
            Ok(RpcReply::Closed) | Err(McpWaitError::Closed) => {
                Err(RpcFailure::Error("Connection closed".to_string()))
            }
            Err(McpWaitError::Cancelled(reason)) => {
                let _ = self.notify(
                    "notifications/cancelled",
                    Some(json!({"requestId": id, "reason": cancel_reason_text(&reason)})),
                );
                Err(RpcFailure::Cancelled(reason))
            }
            Err(McpWaitError::Timeout(error)) => match on_timeout {
                RpcTimeout::Wait => Err(RpcFailure::Timeout(error.message)),
                RpcTimeout::Cancel => {
                    let text = format!("MCP error -32001: {}", error.message);
                    let _ = self.notify(
                        "notifications/cancelled",
                        Some(json!({"requestId": id, "reason": format!("McpError: {text}")})),
                    );
                    Err(RpcFailure::Timeout(text))
                }
            },
        }
    }

    /// Stops the server's process tree and closes the pipes (the error of a survivor is the
    /// original's logged warning: dropped).
    fn close(&self) {
        let _ = self.transport.close();
    }
}

impl RpcState {
    /// One event of the transport, on its reader thread.
    fn handle(&self, event: TransportEvent) {
        match event {
            TransportEvent::Message(message) => self.handle_message(&message),
            TransportEvent::Error(_) => {}
            TransportEvent::Closed => {
                self.closed.store(true, Ordering::SeqCst);
                let pending: Vec<Sender<RpcReply>> =
                    relock(&self.pending).drain().map(|(_, tx)| tx).collect();
                for tx in pending {
                    let _ = tx.send(RpcReply::Closed);
                }
                let handler = relock(&self.on_close).take();
                if let Some(handler) = handler {
                    handler();
                }
            }
        }
    }

    fn handle_message(&self, message: &Value) {
        let id = message.get("id");
        match message.get("method").and_then(Value::as_str) {
            Some(method) if id.is_some() => self.answer_request(method, id.cloned()),
            Some("notifications/progress") => {
                let params = &message["params"];
                let Some(token) = params.get("progressToken").and_then(Value::as_i64) else {
                    return;
                };
                let callback = relock(&self.progress).get(&token).cloned();
                if let (Some(callback), Some(progress)) =
                    (callback, params.get("progress").and_then(Value::as_f64))
                {
                    callback(&McpToolCallProgress {
                        progress,
                        total: params.get("total").and_then(Value::as_f64),
                        message: params
                            .get("message")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    });
                }
            }
            Some(MCP_NOTIFICATION_TOOLS_LIST_CHANGED) => {
                let handler = relock(&self.on_tools_changed).clone();
                if let Some(handler) = handler {
                    handler();
                }
            }
            Some(_) => {}
            None => {
                let Some(id) = id.and_then(Value::as_i64) else {
                    return;
                };
                let Some(tx) = relock(&self.pending).remove(&id) else {
                    return;
                };
                let reply = match message.get("error") {
                    Some(error) => RpcReply::Error {
                        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                        message: error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    },
                    None => RpcReply::Result(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = tx.send(reply);
            }
        }
    }

    /// A request of the server: `ping` is answered, everything else is `Method not found`.
    fn answer_request(&self, method: &str, id: Option<Value>) {
        let Some(transport) = self.transport.get().and_then(Weak::upgrade) else {
            return;
        };
        let mut reply = Map::new();
        reply.insert("jsonrpc".into(), Value::from("2.0"));
        reply.insert("id".into(), id.unwrap_or(Value::Null));
        if method == "ping" {
            reply.insert("result".into(), json!({}));
        } else {
            reply.insert(
                "error".into(),
                json!({"code": -32601, "message": "Method not found"}),
            );
        }
        let _ = transport.send(&Value::Object(reply));
    }
}

/// `sanitizeMcpStdioStderr`: terminal control sequences removed and credentials redacted
/// (bearer tokens, authorization values, sensitive query parameters and keys, URL passwords).
pub fn sanitize_mcp_stdio_stderr(text: &str) -> String {
    static RULES: OnceLock<Vec<(JsRegex, Option<&'static str>)>> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        let sensitive = r"(?:[a-z0-9_.-]*[_-])?(?:api[_-]?key|access[_-]?key|secret(?:[_-]?key)?|private[_-]?key|token|password|passwd|pass|mysql_pass|mysql_password)";
        let quoted = r#"(["'])(?:\\.|(?!\2)[^\\\r\n])*\2"#;
        let ansi = concat!(
            r"[\x1B\x9B][[\]()#;?]*(?:(?:(?:(?:;[-a-zA-Z\d\/#&.:=?%@~_]+)*",
            r"|[a-zA-Z\d]+(?:;[-a-zA-Z\d\/#&.:=?%@~_]*)*)?(?:\x07|\x1B\x5C|\x9C))",
            r"|(?:(?:\d{1,4}(?:;\d{0,4})*)?[\dA-PR-TZcf-ntqry=><~]))"
        );
        let compile = |pattern: String| JsRegex::new(&pattern, "gi").expect("a valid pattern");
        vec![
            (JsRegex::new(ansi, "g").expect("a valid pattern"), Some("")),
            (compile(r#"(bearer\s+)[^\s"']+"#.to_string()), Some("$1[Redacted]")),
            (compile(r"(\bauthorization\b\s*[:=]\s*)(bearer\s+)?[^\r\n]+".to_string()), None),
            (compile(format!(r"([?&]{sensitive}=)[^&\s]+")), Some("$1[Redacted]")),
            (
                compile(format!(r#"(["']{sensitive}["']\s*:\s*){quoted}"#)),
                Some("$1$2[Redacted]$2"),
            ),
            (
                compile(format!(r"(\b{sensitive}\b\s*[:=]\s*){quoted}")),
                Some("$1$2[Redacted]$2"),
            ),
            (
                compile(format!(r#"(\b{sensitive}\b\s*[:=]\s*)(["']?)[^\s"',;)}}]+"#)),
                Some("$1$2[Redacted]"),
            ),
            (
                compile(r"([a-z][a-z0-9+.-]*:\/\/)[^:\s/@]+:[^@\s/]+@".to_string()),
                Some("$1[Redacted]@"),
            ),
        ]
    });
    let mut result = text.to_string();
    for (regex, replacement) in rules {
        result = match replacement {
            Some(template) => regex.replace_all(&result, template),
            None => regex.replace_all_with(&result, |captures| {
                let prefix = captures.get(1).map_or("", |m| m.as_str());
                let bearer = if captures.get(2).is_some() {
                    "Bearer "
                } else {
                    ""
                };
                format!("{prefix}{bearer}[Redacted]")
            }),
        };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::process_tree::process_table;
    use std::path::PathBuf;
    use std::time::Instant;

    /// The stand-in server (POSIX sh, newline-delimited JSON-RPC): arguments `<log> <set>
    /// [<delay s>]`. It logs its spawn and every line it reads to `<log>` (`<pid>\t...`), and
    /// answers `initialize`, `tools/list` (sets `full`, `small`, `bad`), `tools/call` (echo,
    /// slow with a progress notification, crash, fail, grow = `tools/list_changed`) and `ping`.
    /// Set `full` also starts a `sleep` child, so that the process group has two members.
    pub(crate) const STAND_IN: &str = r#"log="$1"; set="${2:-full}"; delay="${3:-0}"
note() { printf '%s\t%s\n' "$$" "$1" >> "$log"; }
send() { printf '%s\n' "$1"; }
note "spawn $(pwd) ${MCP_FLAG:-none}"
trap 'note sigterm; exit 0' TERM
if [ "$set" = full ]; then sleep 300 & fi
if [ "$delay" != 0 ]; then sleep "$delay"; fi
echo_tool='{"name":"echo","description":"Echoes the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]},"annotations":{"readOnlyHint":true}}'
slow_tool='{"name":"slow","description":"Answers after ms milliseconds.","inputSchema":{"type":"object","properties":{"ms":{"type":"number"}}}}'
while IFS= read -r line; do
  note "recv $line"
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)}$/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  result() { send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"stand-in","version":"0.0.1"}}' ;;
    tools/list)
      case "$set" in
        small) result '{"tools":['"$echo_tool"','"$slow_tool"']}' ;;
        bad) result '{"tools":['"$echo_tool"','"$slow_tool"',{"name":"noschema","description":"A tool without an input schema."}]}' ;;
        *) extra=''; if [ -f "$log.grown" ]; then extra=',{"name":"extra","inputSchema":{"type":"object"}}'; fi
           result '{"tools":['"$echo_tool"','"$slow_tool"',{"name":"crash","inputSchema":{"type":"object"}},{"name":"fail","inputSchema":{"type":"object"},"annotations":{"destructiveHint":true}},{"name":"grow","inputSchema":{"type":"object"}}'"$extra"']}' ;;
      esac ;;
    tools/call)
      name=$(printf '%s' "$line" | sed -n 's/.*"params":{"name":"\([^"]*\)".*/\1/p')
      case "$name" in
        echo) text=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"text":"\([^"]*\)".*/\1/p')
              result '{"content":[{"type":"text","text":"echo: '"$text"'"}]}' ;;
        slow) ms=$(printf '%s' "$line" | sed -n 's/.*"arguments":{"ms":\([0-9]*\)}.*/\1/p')
              token=$(printf '%s' "$line" | sed -n 's/.*"progressToken":\([0-9][0-9]*\).*/\1/p')
              if [ -n "$token" ]; then send '{"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":'"$token"',"progress":1,"total":2,"message":"halfway"}}'; fi
              ( sleep "$(awk "BEGIN{print $ms/1000}")"; note "slow-finished $ms"; result '{"content":[{"type":"text","text":"slow done"}]}' ) & ;;
        crash) note crash-exit; exit 3 ;;
        fail) result '{"content":[{"type":"text","text":"it broke"}],"isError":true}' ;;
        grow) : > "$log.grown"; send '{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}'; result '{"content":[{"type":"text","text":"grown"}]}' ;;
        *) send '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32602,"message":"Unknown tool: '"$name"'"}}' ;;
      esac ;;
    ping) result '{}' ;;
    notifications/*) ;;
    *) if [ -n "$id" ]; then send '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32601,"message":"Method not found"}}'; fi ;;
  esac
done
note stdin-end
"#;

    /// A scratch directory beside the test executable holding the stand-in.
    fn scratch(tag: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable");
        let dir = exe
            .parent()
            .expect("a directory")
            .join(format!("mcp-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch directory");
        std::fs::write(dir.join("server.sh"), STAND_IN).expect("the stand-in");
        let _ = std::fs::remove_file(dir.join("server.log.grown"));
        std::fs::write(dir.join("server.log"), "").expect("the log");
        dir
    }

    fn stdio(dir: &std::path::Path, args: &[&str], extra: Value) -> McpServerConfig {
        let mut value = json!({
            "type": "stdio",
            "command": "sh",
            "args": [dir.join("server.sh").display().to_string(), dir.join("server.log").display().to_string()],
        });
        let list = value["args"].as_array_mut().expect("args");
        list.extend(args.iter().map(|arg| Value::from(*arg)));
        for (key, field) in extra.as_object().cloned().unwrap_or_default() {
            value[key] = field;
        }
        serde_json::from_value(value).expect("a stdio declaration")
    }

    /// The pids that the stand-in logged as started.
    pub(crate) fn spawned(log: &std::path::Path) -> Vec<i32> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\tspawn "))
            .filter_map(|line| line.split('\t').next()?.parse().ok())
            .collect()
    }

    /// The living processes of the process groups `groups` (each server leads its group).
    pub(crate) fn alive_in_groups(groups: &[i32]) -> usize {
        process_table()
            .iter()
            .filter(|row| groups.contains(&row.pgid) && !row.zombie)
            .count()
    }

    /// The log lines holding `pattern` once there are `count` of them (5 s at most): the
    /// stand-in logs a line when it reads it, after the client has moved on.
    fn await_log(dir: &std::path::Path, pattern: &str, count: usize) -> Vec<String> {
        let started = Instant::now();
        loop {
            let lines = log_lines(dir, pattern);
            if lines.len() >= count || started.elapsed() > Duration::from_secs(5) {
                return lines;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn log_lines(dir: &std::path::Path, pattern: &str) -> Vec<String> {
        std::fs::read_to_string(dir.join("server.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains(pattern))
            .map(|line| {
                line.split_once('\t')
                    .map_or("", |(_, rest)| rest)
                    .to_string()
            })
            .collect()
    }

    fn request(server: &str, tool: &str, arguments: Value) -> McpCallToolRequest {
        serde_json::from_value(json!({
            "serverName": server,
            "toolName": tool,
            "arguments": arguments,
            "trace": {"traceId": "trace_placeholder", "sessionId": "sess_placeholder"},
            "runtimeScope": "main",
            "workspacePath": "/w",
            "workspaceKey": "/w",
        }))
        .expect("a request")
    }

    fn text_of(result: &McpToolCallResult) -> String {
        result.content[0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// D2 of the design against the stand-in: statuses and texts of every kind of server, the
    /// handshake on the wire, calls, progress, the timeout's cancel, a crash and the reconnect,
    /// an unknown tool, `tools/list_changed`, disconnect, close; at the end the process table
    /// holds no process of any server's group.
    #[test]
    fn servers_connect_call_crash_reconnect_and_stop() {
        let dir = scratch("adapter");
        let log = dir.join("server.log");
        let env: EnvRecord = std::env::vars()
            .filter(|(key, _)| key == "PATH")
            .chain([("HOME".to_string(), dir.display().to_string())])
            .collect();
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions {
            client_name: "polybius".to_string(),
            client_version: "9.9.9".to_string(),
            env,
            working_directory: Some(dir.display().to_string()),
        });
        let missing = dir.join("no-such-program").display().to_string();
        let servers = vec![
            (
                "stand-in".to_string(),
                stdio(&dir, &["full"], json!({"env": {"MCP_FLAG": "from-config"}})),
            ),
            ("probe.two".to_string(), stdio(&dir, &["small"], json!({}))),
            ("bad.tools".to_string(), stdio(&dir, &["bad"], json!({}))),
            (
                "gone".to_string(),
                serde_json::from_value(json!({"type": "stdio", "command": missing})).expect("decl"),
            ),
            (
                "slowstart".to_string(),
                stdio(&dir, &["small", "3"], json!({"timeoutMs": 1200})),
            ),
            (
                "off".to_string(),
                stdio(&dir, &["small"], json!({"enabled": false})),
            ),
            (
                "remote".to_string(),
                serde_json::from_value(json!({"type": "http", "url": "http://127.0.0.1:9/mcp"}))
                    .expect("decl"),
            ),
        ];
        let started = Instant::now();
        let snapshot = adapter
            .connect_configured_servers(
                &servers,
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("a snapshot");
        assert!(
            started.elapsed() < Duration::from_millis(2_500),
            "{:?}",
            started.elapsed()
        );
        let status = |name: &str| snapshot.statuses.get(name).expect("a status").clone();
        let brief = |name: &str| {
            let s = status(name);
            (
                s.status,
                s.tool_count,
                s.error,
                s.failure_kind,
                s.protocol_era,
            )
        };
        assert_eq!(
            brief("stand-in"),
            (
                McpServerStatusKind::Connected,
                5,
                None,
                None,
                Some(McpProtocolEra::Legacy)
            )
        );
        assert_eq!(brief("probe.two").1, 2);
        assert_eq!(
            brief("bad.tools"),
            (
                McpServerStatusKind::Failed,
                0,
                Some("Invalid result for tools/list: [\n  {\n    \"expected\": \"object\",\n    \"code\": \"invalid_type\",\n    \"path\": [\n      \"tools\",\n      2,\n      \"inputSchema\"\n    ],\n    \"message\": \"Invalid input: expected object, received undefined\"\n  }\n]".to_string()),
                Some(McpServerFailureKind::ToolListFailed),
                None
            )
        );
        assert_eq!(
            brief("gone"),
            (
                McpServerStatusKind::Failed,
                0,
                Some(format!(
                    "ENOENT: no such file or directory, posix_spawn '{missing}'"
                )),
                Some(McpServerFailureKind::ProcessStartFailed),
                None
            )
        );
        assert_eq!(
            brief("slowstart"),
            (
                McpServerStatusKind::Failed,
                0,
                Some("MCP server slowstart connection timed out after 1200ms".to_string()),
                Some(McpServerFailureKind::ConnectionTimeout),
                None
            )
        );
        assert_eq!(brief("off").0, McpServerStatusKind::Disabled);
        assert_eq!(
            brief("remote"),
            (
                McpServerStatusKind::Failed,
                0,
                Some(UNSUPPORTED_TRANSPORT_TEXT.to_string()),
                Some(McpServerFailureKind::RuntimeUnavailable),
                None
            )
        );
        let names: Vec<String> = snapshot
            .tools
            .iter()
            .filter_map(|t| t.name.clone())
            .collect();
        assert_eq!(
            names,
            [
                "mcp__stand-in__echo",
                "mcp__stand-in__slow",
                "mcp__stand-in__crash",
                "mcp__stand-in__fail",
                "mcp__stand-in__grow",
                "mcp__probe_two__echo",
                "mcp__probe_two__slow"
            ]
        );
        // The handshake on the wire (the original's bytes but for clientInfo, decision O8).
        let first: Vec<String> = log_lines(&dir, "recv ").into_iter().take(3).collect();
        assert!(first.contains(&r#"recv {"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{"extensions":{"io.modelcontextprotocol/ui":{"mimeTypes":["text/html;profile=mcp-app"]}}},"clientInfo":{"name":"polybius","version":"9.9.9"}},"jsonrpc":"2.0","id":0}"#.to_string()), "{first:?}");
        assert!(log_lines(&dir, "recv ").contains(
            &r#"recv {"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string()
        ));
        assert!(
            log_lines(&dir, "recv ")
                .contains(&r#"recv {"method":"tools/list","jsonrpc":"2.0","id":1}"#.to_string())
        );
        assert_eq!(
            log_lines(&dir, "spawn ")
                .iter()
                .filter(|l| l.ends_with(" from-config"))
                .count(),
            1
        );

        // A call, its request context, a progress notification.
        let never = CancelToken::new();
        let echo = adapter
            .call_tool(
                &request("stand-in", "echo", json!({"text": "hi"})),
                &McpCallToolOptions::default(),
                &never,
            )
            .expect("echo");
        assert_eq!(text_of(&echo), "echo: hi");
        let recv_call = log_lines(&dir, r#""name":"echo","arguments":{"text":"hi"}"#);
        assert_eq!(
            recv_call,
            [
                r#"recv {"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"},"_meta":{"trace_id":"trace_placeholder","session_id":"sess_placeholder","runtime_scope":"main","workspace_path":"/w","workspace_key":"/w","com.zcode/request-context":{"trace_id":"trace_placeholder","session_id":"sess_placeholder","runtime_scope":"main","workspace_path":"/w","workspace_key":"/w"}}},"jsonrpc":"2.0","id":2}"#
            ]
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let options = McpCallToolOptions {
            on_progress: Some(Arc::new(move |p: &McpToolCallProgress| {
                relock(&sink).push(p.clone())
            })),
            ..McpCallToolOptions::default()
        };
        let slow = adapter
            .call_tool(
                &request("probe.two", "slow", json!({"ms": 100})),
                &options,
                &never,
            )
            .expect("slow");
        assert_eq!(text_of(&slow), "slow done");
        assert_eq!(
            relock(&seen).clone(),
            [McpToolCallProgress {
                progress: 1.0,
                total: Some(2.0),
                message: Some("halfway".to_string())
            }]
        );

        // The executor's timeout: the token fires with its reason, the server is told.
        let timed = CancelToken::new();
        let fire = timed.clone();
        let _timer = zc_rt::Clock::schedule(
            &zc_rt::SystemClock::new(),
            Duration::from_millis(300),
            Box::new(move || {
                fire.cancel(CancelReason::Other(
                    "Error: Tool execution timed out after 300ms".to_string(),
                ));
            }),
        );
        let cut = adapter.call_tool(
            &request("probe.two", "slow", json!({"ms": 4000})),
            &McpCallToolOptions::default(),
            &timed,
        );
        assert!(matches!(cut, Err(PortError::Cancelled(_))));
        assert_eq!(
            await_log(&dir, "notifications/cancelled", 1),
            [
                r#"recv {"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3,"reason":"Error: Tool execution timed out after 300ms"}}"#
            ]
        );
        let user = CancelToken::new();
        user.cancel(CancelReason::User);
        let _ = adapter.call_tool(
            &request("probe.two", "slow", json!({"ms": 4000})),
            &McpCallToolOptions::default(),
            &user,
        );

        // Errors of the server, a crash, the reconnect at the next call.
        let unknown = adapter.call_tool(
            &request("stand-in", "nothere", json!({})),
            &McpCallToolOptions::default(),
            &never,
        );
        assert_eq!(
            unknown.err().map(|e| e.message()),
            Some("MCP error -32602: Unknown tool: nothere".to_string())
        );
        let failed = adapter
            .call_tool(
                &request("stand-in", "fail", json!({})),
                &McpCallToolOptions::default(),
                &never,
            )
            .expect("fail");
        assert_eq!(
            (text_of(&failed), failed.is_error),
            ("it broke".to_string(), Some(true))
        );
        let crash = adapter.call_tool(
            &request("stand-in", "crash", json!({})),
            &McpCallToolOptions::default(),
            &never,
        );
        assert_eq!(
            crash.err().map(|e| e.message()),
            Some("Connection closed".to_string())
        );
        let after = adapter
            .status()
            .expect("statuses")
            .get("stand-in")
            .cloned()
            .expect("status");
        assert_eq!(
            (after.status, after.error.as_deref(), after.failure_kind),
            (
                McpServerStatusKind::Disconnected,
                Some("MCP server connection closed unexpectedly"),
                Some(McpServerFailureKind::UnexpectedDisconnect)
            )
        );
        assert_eq!(
            adapter.list_tools().expect("tools").len(),
            7,
            "the tools stay offered"
        );
        let revived = adapter
            .call_tool(
                &request("stand-in", "echo", json!({"text": "after crash"})),
                &McpCallToolOptions::default(),
                &never,
            )
            .expect("revived");
        assert_eq!(text_of(&revived), "echo: after crash");
        assert_eq!(
            adapter
                .status()
                .expect("s")
                .get("stand-in")
                .map(|s| s.status),
            Some(McpServerStatusKind::Connected)
        );

        // tools/list_changed: the next listing lists that server again.
        assert_eq!(adapter.tool_list_revision(), Some(0));
        adapter
            .call_tool(
                &request("stand-in", "grow", json!({})),
                &McpCallToolOptions::default(),
                &never,
            )
            .expect("grow");
        let started = Instant::now();
        while adapter.tool_list_revision() == Some(0) && started.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(adapter.tool_list_revision(), Some(1));
        assert_eq!(adapter.list_tools().expect("tools").len(), 8);
        assert_eq!(
            adapter
                .status()
                .expect("s")
                .get("stand-in")
                .map(|s| s.tool_count),
            Some(6)
        );

        // Disconnect, then close everything; no process of any server is left.
        let off = adapter
            .disconnect_server("probe.two")
            .expect("ok")
            .expect("a status");
        assert_eq!(
            (off.status, off.tool_count),
            (McpServerStatusKind::Disconnected, 0)
        );
        assert_eq!(adapter.disconnect_server("nope"), Ok(None));
        let groups = spawned(&log);
        assert_eq!(
            groups.len(),
            5,
            "stand-in twice, probe.two, bad.tools, slowstart"
        );
        assert!(alive_in_groups(&groups) >= 2);
        let started = Instant::now();
        adapter.close().expect("closed");
        assert!(
            started.elapsed() < Duration::from_millis(1_500),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(alive_in_groups(&groups), 0);
        assert_eq!(adapter.status().expect("s").len(), 0);
    }

    /// Pinned by lanes/t2/mcp_stderr_probe.ts (the original's function cut out of its source).
    #[test]
    fn stderr_is_sanitized() {
        let cases = [
            ("\u{1b}[31mred\u{1b}[0m", "red"),
            (
                "Authorization: Bearer abc.def",
                "Authorization: Bearer [Redacted]",
            ),
            ("GET /x?api_key=s3cret&b=1", "GET /x?api_key=[Redacted]"),
            (r#"{"MY_TOKEN": "a b"}"#, r#"{"MY_TOKEN": "[Redacted]"}"#),
            ("password=hunter2 next", "password=[Redacted] next"),
            ("https://user:pw@host/x", "https://[Redacted]@host/x"),
            ("plain text", "plain text"),
            ("token='q w' then", "token='[Redacted]' then"),
            ("x-access-key: abc;def", "x-access-key: [Redacted];def"),
        ];
        for (input, expected) in cases {
            assert_eq!(sanitize_mcp_stdio_stderr(input), expected, "{input}");
        }
    }
}
