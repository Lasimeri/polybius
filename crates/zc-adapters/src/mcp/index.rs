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
//! - Remote servers (lane t22 run 2): an `http` server connects through the streamable HTTP
//!   transport and an `sse` server through the SSE transport of `http_transport.rs`, with the
//!   OAuth token provider of `oauth_provider.rs` when `resolveAuthorizationCodeOAuthConfig`
//!   gives a configuration (official auth and `client_credentials` are not ported: no
//!   provider). A connect that fails with an authentication error runs phase 2
//!   (`oauth_interactive.rs`) once and connects again, as the original. Differences: phase 2
//!   runs only when [`McpRemoteOptions`] has `open_authorization_url` or
//!   `on_authorization_required` (without either nobody could show the URL; the server is
//!   `failed` with the authentication error and `oauth_authorization_failed`); the connect
//!   blocks the caller's thread for the transaction (300 s at most, or until the cancel
//!   token fires): the caller wait budget `oauthAuthorizationTimeoutMs` is not ported; the
//!   run-time OAuth recovery of a tool call (`recoverToolCallAuthorization`) is not ported;
//!   the lease directory beside the credential file is created before phase 2. The SDK's
//!   undici `fetch failed` is the text of an unreachable server, asked straight (rows of
//!   lanes/t23/mcp_fetch_node_probe.out; the SSE transport adds the cause).
//!   [`UNSUPPORTED_TRANSPORT_TEXT`] is kept as a public item but no longer used.
//!   Official MCP auth, elicitation, resources and their subscriptions, MCP Apps connections,
//!   telemetry and logging are not ported.
//! - `createMcpAdapterConnectionPool` (210 to 223) hands its logger and its telemetry to the pool
//!   of `pool.rs`, whose clock its caller gives (the original has engine timers). An adapter of
//!   the port has no place for these options of the original (118 to 147), so a pooled one does
//!   not get them either: `connectionContext`, `logger`, `telemetry`, `officialMcpAuth`,
//!   `elicitation`, `notifications`; and `mcpOAuth`, which the port sets on one adapter
//!   ([`McpAdapter::set_remote_options`]), has no way through the pool. Nothing in the program
//!   calls the function yet. `network` reaches the stdio servers only: the remote transports and
//!   the token provider do not take it yet. The debug text of [`CreateMcpAdapterOptions`] names
//!   the values of the environment by their lengths and says whether there is a policy.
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
//!   the given environment), then `buildMcpStdioEnv` of `network.rs`, then the declaration's
//!   `env`; no runtime directory is put in front of PATH (polybius has no bundled Node). A
//!   server gets the program's proxy, no-proxy list and CA file, from
//!   [`CreateMcpAdapterOptions::network`] or else from the program's own variables, as
//!   `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` (these also in small letters), `NO_PROXY`,
//!   `no_proxy`, `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`
//!   and `GIT_SSL_CAINFO`. The passthrough variable is applied and not handed on (record
//!   lanes/t23/mcp_network_probe.out, 13 rows). Variables of these names in the given
//!   environment are taken out, as in the original, and only the program's own settings put them
//!   back (its row "usual variables, no settings").
//! - A remote server, its token provider and the interactive authorization are asked through
//!   `createMcpTransportFetch` of `network.rs`: through the program's own proxy variable or the
//!   proxy of [`CreateMcpAdapterOptions::network`], past it for the program's own or a configured
//!   no-proxy list, and straight to the server otherwise; the usual `HTTP_PROXY` is not followed
//!   (records lanes/t23/mcp_fetch_probe.out, 22 rows, and mcp_fetch_node_probe.out, 44 rows; the
//!   interactive authorization's own requests, an `https` server that answers and a CA file with
//!   a certificate in it have no row).
//! - `officialMcpAuth` (the fetch of the official auth) is an account feature: not read, not
//!   built.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use crate::network::proxy_fetch::NetworkFetch;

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
use zc_shared::runtime_env::EnvRecord;
use zc_shared::zcode_protocol::index::McpServerFailureKind;

use super::descriptor::normalize_mcp_tool_descriptor;
use super::http_transport::{
    HttpTransportError, HttpTransportOptions, SseClientTransport, StreamableHttpClientTransport,
};
use super::network::{
    McpNetworkEnvOptions, NetworkEgressEnvPolicy, build_mcp_stdio_env, create_mcp_transport_fetch,
};
use super::oauth::{create_credential_key_prefix, credential_store_or_default};
use super::oauth_credentials::McpOAuthCredentialStore;
use super::oauth_errors::{McpOAuthError, classify_interactive_authorization_trigger};
use super::oauth_interactive::{
    CreateMcpOAuthCallbackServer, MCP_OAUTH_AUTHORIZATION_TRANSACTION_TTL_MS,
    McpAuthorizationCodeOAuthConfig, McpInteractiveAuthorizationInput,
    McpInteractiveAuthorizationOutcome, McpOAuthAuthorizationCallback,
    run_mcp_interactive_authorization,
};
use super::oauth_provider::{CreateMcpOAuthTokenProviderInput, create_mcp_oauth_token_provider};
use super::stdio_transport::{
    ProcessTreeStdioClientTransport, StdioServerParameters, TransportEvent, TransportListener,
};
use super::timeout::{
    McpWaitError, create_mcp_deadline, remaining_mcp_deadline, remaining_mcp_deadline_ms,
};
use zc_contracts::interfaces::mcp_port::McpOAuthConfig;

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
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CreateMcpAdapterOptions {
    /// `clientInfo.name` (`zcode` when empty).
    pub client_name: String,
    /// `clientInfo.version` (`0.0.0` when empty).
    pub client_version: String,
    /// The application's environment the servers inherit (`process.env` in the original).
    pub env: EnvRecord,
    /// The configured proxy, no-proxy list and CA file; without them those of `env` hold.
    pub network: Option<NetworkEgressEnvPolicy>,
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
        remote: Mutex::new(McpRemoteOptions::default()),
    })
}

/// What [`create_mcp_adapter_connection_pool`] takes: the options of each adapter, and beside
/// them what the original keeps in the same object for the pool. The clock (of the pool's idle
/// timers) is the port's own: the original uses the engine's timers.
pub struct McpAdapterConnectionPoolOptions {
    pub adapter: CreateMcpAdapterOptions,
    pub logger: Option<Arc<dyn zc_contracts::logging::logger::Logger>>,
    pub telemetry: Option<super::telemetry::McpTelemetryTracker>,
    pub clock: Arc<dyn zc_rt::Clock>,
}

/// The options of one pooled adapter: the pool's, in the directory of the connection, else in
/// their own. An empty directory is a directory (`??`).
fn pooled_adapter_options(
    options: &CreateMcpAdapterOptions,
    working_directory: Option<String>,
) -> CreateMcpAdapterOptions {
    CreateMcpAdapterOptions {
        working_directory: working_directory.or_else(|| options.working_directory.clone()),
        ..options.clone()
    }
}

/// `createMcpAdapterConnectionPool`: a pool whose connections are adapters of this file. The
/// header names what an adapter of the port does not take.
pub fn create_mcp_adapter_connection_pool(
    options: McpAdapterConnectionPoolOptions,
) -> super::pool::McpConnectionPool {
    let adapter = options.adapter;
    super::pool::create_mcp_connection_pool(super::pool::McpConnectionPoolOptions {
        create_adapter: Arc::new(move |input| {
            create_mcp_adapter(pooled_adapter_options(&adapter, input.working_directory))
        }),
        idle_grace_ms: None,
        logger: options.logger,
        telemetry: options.telemetry,
        clock: options.clock,
    })
}

/// The environment prints as its names with the length of each value: a variable can hold a key.
impl std::fmt::Debug for CreateMcpAdapterOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        struct Lengths<'a>(&'a EnvRecord);
        impl std::fmt::Debug for Lengths<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let mut map = f.debug_map();
                for (name, value) in self.0 {
                    map.entry(name, &format_args!("{} bytes", value.len()));
                }
                map.finish()
            }
        }
        // The policy's proxy can hold a password.
        let network = match self.network {
            Some(_) => "present",
            None => "absent",
        };
        f.debug_struct("CreateMcpAdapterOptions")
            .field("client_name", &self.client_name)
            .field("client_version", &self.client_version)
            .field("env", &Lengths(&self.env))
            .field("network", &network)
            .field("working_directory", &self.working_directory)
            .finish()
    }
}

/// The options of remote (`http`, `sse`) servers: `mcpOAuth` (`McpOAuthRuntimeOptions`) of the
/// original's adapter options. Set with [`McpAdapter::set_remote_options`];
/// [`CreateMcpAdapterOptions`] keeps its fields.
#[derive(Clone, Default)]
pub struct McpRemoteOptions {
    /// `credentialStore` (`None`: the shared store of `auth::shared_credentials` under the
    /// process's `HOME`).
    pub credential_store: Option<Arc<dyn McpOAuthCredentialStore>>,
    /// The callback listener (`None`: the real one on 127.0.0.1).
    pub create_callback_server: Option<CreateMcpOAuthCallbackServer>,
    /// `openAuthorizationUrl` (the program passes the browser opener of `auth::browser`).
    pub open_authorization_url: Option<McpOAuthAuthorizationCallback>,
    /// `onAuthorizationRequired`.
    pub on_authorization_required: Option<McpOAuthAuthorizationCallback>,
}

/// The adapter (`NodeMcpAdapter`).
pub struct McpAdapter {
    options: CreateMcpAdapterOptions,
    this: Weak<McpAdapter>,
    inner: Mutex<Inner>,
    changed: Condvar,
    remote: Mutex<McpRemoteOptions>,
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

    /// Sets the options of remote servers (`mcpOAuth` of the original's adapter options).
    pub fn set_remote_options(&self, options: McpRemoteOptions) {
        *relock(&self.remote) = options;
    }

    /// The remote half of `createTransport` with `createOAuthClientProvider`: the address of an
    /// `http` or `sse` server and the options of its transport, the token provider among them.
    fn remote_transport_options(
        &self,
        name: &str,
        config: &McpServerConfig,
        oauth: Option<(
            &McpAuthorizationCodeOAuthConfig,
            &Arc<dyn McpOAuthCredentialStore>,
        )>,
    ) -> (String, HttpTransportOptions) {
        let (url, headers) = match config {
            McpServerConfig::Http(http) => (http.url.clone(), http.headers.as_ref()),
            McpServerConfig::Sse(sse) => (sse.url.clone(), sse.headers.as_ref()),
            McpServerConfig::Stdio(_) => unreachable!("stdio servers connect through stdio"),
        };
        let fetch = self.transport_fetch();
        let auth_provider = oauth.map(|(oauth, store)| {
            create_mcp_oauth_token_provider(CreateMcpOAuthTokenProviderInput {
                static_client_id: oauth.client_id.clone(),
                credential_store: store.clone(),
                fetch_fn: Some(fetch.clone()),
                key_prefix: create_credential_key_prefix(name, &url, oauth),
                logger: None,
                server_name: name.to_string(),
                server_url: url.clone(),
            })
        });
        let options = HttpTransportOptions {
            headers: headers
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect(),
            auth_provider,
            fetch: Some(fetch),
            reconnection: None,
        };
        (url, options)
    }

    /// `createMcpTransportFetch({ env: this.env, network: this.network })`.
    fn transport_fetch(&self) -> NetworkFetch {
        create_mcp_transport_fetch(&McpNetworkEnvOptions {
            env: self.options.env.clone(),
            network: self.options.network.clone(),
        })
    }

    /// `openServerConnection` for an `http` or `sse` server: the transport with the OAuth
    /// token provider, the handshake, the tool listing; an authentication failure runs phase 2
    /// (the interactive authorization) once and connects again.
    fn open_remote_connection(
        &self,
        name: &str,
        config: &McpServerConfig,
        generation: u64,
        oauth_attempted: bool,
        abort: &CancelToken,
    ) -> McpServerStatus {
        let timeout_ms = base_of(config).timeout_ms.unwrap_or(DEFAULT_MCP_TIMEOUT_MS);
        let timeout = u64::try_from(timeout_ms).unwrap_or(0);
        let no_stderr = Mutex::new(String::new());
        let attempt = Attempt {
            name,
            config,
            generation,
            stderr: &no_stderr,
        };
        let remote = relock(&self.remote).clone();
        let oauth_config = resolve_authorization_code_oauth_config(config);
        let store = oauth_config
            .as_ref()
            .map(|_| credential_store_or_default(remote.credential_store.clone()));
        let (url, options) =
            self.remote_transport_options(name, config, oauth_config.as_ref().zip(store.as_ref()));
        let sse = matches!(config, McpServerConfig::Sse(_));
        let connect_message =
            format!("MCP server {name} connection timed out after {timeout_ms}ms");
        let started = RpcClient::start_remote(&url, sse, options, Duration::from_millis(timeout));
        let (client, auth_error, failure) = match started {
            Ok(client) => {
                let client = Arc::new(client);
                self.with_record(|inner| {
                    if inner.is_current(name, generation)
                        && let Some(record) = inner.get_mut(name)
                    {
                        record.client = Some(client.clone());
                    }
                });
                match self.handshake(&client, timeout, &connect_message, abort) {
                    Ok(()) => (Some(client), None, None),
                    Err(failure) => {
                        let auth = client.transport.take_auth_error();
                        (Some(client), auth, Some(failure))
                    }
                }
            }
            Err(HttpTransportError::Auth(error)) => {
                let failure = ConnectFailure {
                    message: error.message(),
                    timeout: false,
                };
                (None, Some(error), Some(failure))
            }
            Err(error) => {
                let failure = ConnectFailure {
                    message: error.message(),
                    timeout: false,
                };
                (None, None, Some(failure))
            }
        };
        if let Some(failure) = failure {
            let trigger = if oauth_attempted {
                None
            } else {
                auth_error
                    .as_ref()
                    .and_then(classify_interactive_authorization_trigger)
            };
            if let (Some(trigger), Some(oauth), Some(store)) = (trigger, &oauth_config, &store) {
                if let Some(client) = &client {
                    client.close();
                }
                if remote.open_authorization_url.is_none()
                    && remote.on_authorization_required.is_none()
                {
                    // Nobody can show the authorization URL: no phase 2 (see the header).
                    return self.fail_connection(
                        &attempt,
                        failure,
                        McpServerFailureKind::OauthAuthorizationFailed,
                        None,
                    );
                }
                let outcome = self.run_interactive_authorization(
                    name, &url, oauth, store, &remote, &trigger, abort,
                );
                return match outcome {
                    McpInteractiveAuthorizationOutcome::Authorized
                    | McpInteractiveAuthorizationOutcome::AlreadyAuthorized => {
                        self.open_remote_connection(name, config, generation, true, abort)
                    }
                    McpInteractiveAuthorizationOutcome::Pending { .. } => self.fail_connection(
                        &attempt,
                        ConnectFailure {
                            message: format!(
                                "MCP server {name} OAuth authorization is still in progress; complete it in the browser and reconnect"
                            ),
                            timeout: false,
                        },
                        McpServerFailureKind::OauthAuthorizationFailed,
                        None,
                    ),
                    McpInteractiveAuthorizationOutcome::Failed { error } => self.fail_connection(
                        &attempt,
                        ConnectFailure {
                            message: error.message(),
                            timeout: false,
                        },
                        McpServerFailureKind::OauthAuthorizationFailed,
                        None,
                    ),
                };
            }
            return self.fail_connection(
                &attempt,
                failure,
                McpServerFailureKind::NetworkUnreachable,
                client,
            );
        }
        let Some(client) = client else {
            unreachable!("a connect without a failure has a client")
        };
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
                return self.fail_connection(
                    &attempt,
                    failure,
                    McpServerFailureKind::ToolListFailed,
                    Some(client),
                );
            }
        };
        self.finish_connection(name, config, generation, client, &tools_listed)
    }

    /// The connected record: tools normalized, the status, the close and change handlers.
    fn finish_connection(
        &self,
        name: &str,
        config: &McpServerConfig,
        generation: u64,
        client: Arc<RpcClient>,
        tools_listed: &[Value],
    ) -> McpServerStatus {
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

    /// `runInteractiveOAuthAuthorization`: phase 2 with the transaction lifetime of the
    /// original (300 s) and the caller's cancel token.
    #[allow(clippy::too_many_arguments)]
    fn run_interactive_authorization(
        &self,
        name: &str,
        url: &str,
        oauth: &McpAuthorizationCodeOAuthConfig,
        store: &Arc<dyn McpOAuthCredentialStore>,
        remote: &McpRemoteOptions,
        trigger: &super::oauth_errors::InteractiveAuthorizationTrigger,
        abort: &CancelToken,
    ) -> McpInteractiveAuthorizationOutcome {
        let key_prefix = create_credential_key_prefix(name, url, oauth);
        let mut requested_scope = oauth.scope.clone();
        if let Some(required) = &trigger.required_scope {
            let token_scope =
                super::oauth_credentials::load_credential_pair(store.as_ref(), &key_prefix)
                    .ok()
                    .flatten()
                    .and_then(|pair| pair.tokens)
                    .and_then(|t| {
                        super::oauth_credentials::oauth_str(&t, "scope").map(str::to_string)
                    });
            let mut union: Vec<String> = Vec::new();
            for part in [
                oauth.scope.as_deref(),
                token_scope.as_deref(),
                Some(required.as_str()),
            ]
            .into_iter()
            .flatten()
            .flat_map(str::split_whitespace)
            {
                if !union.iter().any(|s| s == part) {
                    union.push(part.to_string());
                }
            }
            requested_scope = (!union.is_empty()).then(|| union.join(" "));
        }
        let input = McpInteractiveAuthorizationInput {
            adapter_instance_id: None,
            config: oauth.clone(),
            credential_store: store.clone(),
            create_callback_server: remote.create_callback_server.clone(),
            fetch_fn: Some(self.transport_fetch()),
            force_reauthorization: trigger.reason
                == super::oauth_errors::McpOAuthInteractiveRequiredReason::InsufficientScope,
            key_prefix,
            logger: None,
            on_authorization_required: remote.on_authorization_required.clone(),
            open_authorization_url: remote.open_authorization_url.clone(),
            requested_scope,
            resource_metadata_url: trigger.resource_metadata_url.clone(),
            server_name: name.to_string(),
            server_url: url.to_string(),
            transaction_ttl_ms: Some(MCP_OAUTH_AUTHORIZATION_TRANSACTION_TTL_MS),
        };
        // The lease is a non-recursive mkdir beside the credential file: its directory must
        // exist (the original assumes the data root exists; polybius may not have created it).
        if let Some(dir) = std::path::Path::new(&store.file_path()).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match run_mcp_interactive_authorization(&input, abort) {
            Ok(outcome) => outcome,
            Err(error) => McpInteractiveAuthorizationOutcome::Failed { error },
        }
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
        // The SDK's Client hands the negotiated version to an HTTP transport, which sends it as
        // `mcp-protocol-version` from then on.
        client.transport.set_protocol_version(version);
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
        let inherited = build_mcp_stdio_env(&McpNetworkEnvOptions {
            env: self.options.env.clone(),
            network: self.options.network.clone(),
        });
        for (key, value) in inherited {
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

/// `resolveAuthorizationCodeOAuthConfig`: the `authorization_code` configuration of a remote
/// server; `None` for stdio, for `client_credentials`, and for a server whose configured
/// headers carry an `Authorization` header; without an `oauth` field the default
/// `{ type: "authorization_code" }` (the server's `WWW-Authenticate` / discovery decides).
/// The official authentication branch is not ported (decision of the project).
pub fn resolve_authorization_code_oauth_config(
    config: &McpServerConfig,
) -> Option<McpAuthorizationCodeOAuthConfig> {
    let (headers, oauth) = match config {
        McpServerConfig::Stdio(_) => return None,
        McpServerConfig::Http(http) => (&http.headers, &http.oauth),
        McpServerConfig::Sse(sse) => (&sse.headers, &sse.oauth),
    };
    match oauth {
        Some(McpOAuthConfig::AuthorizationCode {
            client_id,
            client_secret,
            client_name,
            redirect_path,
            scope,
        }) => {
            return Some(McpAuthorizationCodeOAuthConfig {
                client_id: client_id.clone(),
                client_secret: client_secret.clone(),
                client_name: client_name.clone(),
                redirect_path: redirect_path.clone(),
                scope: scope.clone(),
            });
        }
        Some(McpOAuthConfig::ClientCredentials { .. }) => return None,
        None => {}
    }
    if headers
        .iter()
        .flatten()
        .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
    {
        return None;
    }
    Some(McpAuthorizationCodeOAuthConfig::default())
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
        let abort = cancel.child();
        let McpServerConfig::Stdio(stdio) = config else {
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
            return Ok(self.open_remote_connection(name, config, generation, false, &abort));
        };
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

/// The close handler of a connection and whether the connection has ended, under one lock: a
/// handler that arrives during the end is never lost.
#[derive(Default)]
struct CloseSlot {
    ended: bool,
    handler: Option<CloseHandler>,
}

#[derive(Default)]
struct RpcState {
    next_id: AtomicI64,
    closed: AtomicBool,
    pending: Mutex<HashMap<i64, Sender<RpcReply>>>,
    progress: Mutex<HashMap<i64, McpToolCallProgressCallback>>,
    on_close: Mutex<CloseSlot>,
    on_tools_changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    transport: OnceLock<WeakTransport>,
}

/// The transport of a connection: a stdio process, streamable HTTP, or HTTP with SSE.
#[derive(Clone)]
enum AnyTransport {
    Stdio(Arc<ProcessTreeStdioClientTransport>),
    Http(Arc<StreamableHttpClientTransport>),
    Sse(Arc<SseClientTransport>),
}

enum WeakTransport {
    Stdio(Weak<ProcessTreeStdioClientTransport>),
    Http(Weak<StreamableHttpClientTransport>),
    Sse(Weak<SseClientTransport>),
}

impl WeakTransport {
    fn upgrade(&self) -> Option<AnyTransport> {
        Some(match self {
            WeakTransport::Stdio(t) => AnyTransport::Stdio(t.upgrade()?),
            WeakTransport::Http(t) => AnyTransport::Http(t.upgrade()?),
            WeakTransport::Sse(t) => AnyTransport::Sse(t.upgrade()?),
        })
    }
}

impl AnyTransport {
    fn send(&self, message: &Value) -> Result<(), String> {
        match self {
            AnyTransport::Stdio(t) => t.send(message),
            AnyTransport::Http(t) => t.send(message).map_err(|e| e.message()),
            AnyTransport::Sse(t) => t.send(message).map_err(|e| e.message()),
        }
    }

    fn close(&self) -> Result<(), String> {
        match self {
            AnyTransport::Stdio(t) => t.close(),
            AnyTransport::Http(t) => {
                t.close();
                Ok(())
            }
            AnyTransport::Sse(t) => {
                t.close();
                Ok(())
            }
        }
    }

    fn downgrade(&self) -> WeakTransport {
        match self {
            AnyTransport::Stdio(t) => WeakTransport::Stdio(Arc::downgrade(t)),
            AnyTransport::Http(t) => WeakTransport::Http(Arc::downgrade(t)),
            AnyTransport::Sse(t) => WeakTransport::Sse(Arc::downgrade(t)),
        }
    }

    fn set_protocol_version(&self, version: &str) {
        match self {
            AnyTransport::Stdio(_) => {}
            AnyTransport::Http(t) => t.set_protocol_version(version),
            AnyTransport::Sse(t) => t.set_protocol_version(version),
        }
    }

    fn take_auth_error(&self) -> Option<McpOAuthError> {
        match self {
            AnyTransport::Stdio(_) => None,
            AnyTransport::Http(t) => t.take_auth_error(),
            AnyTransport::Sse(t) => t.take_auth_error(),
        }
    }
}

/// One connection: a transport and the protocol state over it.
struct RpcClient {
    transport: AnyTransport,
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
        let transport = AnyTransport::Stdio(Arc::new(ProcessTreeStdioClientTransport::start(
            server, listener, on_stderr,
        )?));
        let _ = state.transport.set(transport.downgrade());
        Ok(RpcClient { transport, state })
    }

    /// Starts a remote transport (`sse`: the SSE transport, which waits for its endpoint
    /// within `timeout`; else streamable HTTP) and the protocol over it.
    fn start_remote(
        url: &str,
        sse: bool,
        options: HttpTransportOptions,
        timeout: Duration,
    ) -> Result<RpcClient, HttpTransportError> {
        let state = Arc::new(RpcState::default());
        let listener: TransportListener = {
            let state = state.clone();
            Arc::new(move |event: TransportEvent| state.handle(event))
        };
        let transport = if sse {
            AnyTransport::Sse(Arc::new(SseClientTransport::start(
                url, options, listener, timeout,
            )?))
        } else {
            AnyTransport::Http(Arc::new(
                StreamableHttpClientTransport::start(url, options, listener)
                    .map_err(HttpTransportError::Other)?,
            ))
        };
        let _ = state.transport.set(transport.downgrade());
        Ok(RpcClient { transport, state })
    }

    fn set_on_close(&self, handler: CloseHandler) {
        self.state.set_on_close(handler);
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
    /// Stores the close handler; runs it at once when the connection has ended already.
    fn set_on_close(&self, handler: CloseHandler) {
        let mut slot = relock(&self.on_close);
        if slot.ended {
            drop(slot);
            handler();
        } else {
            slot.handler = Some(handler);
        }
    }

    /// The end of the connection, in the order of the SDK's `Protocol._onclose`
    /// (`shared/protocol.js` 248 to 269): the close handler first, which records the lost
    /// connection, then the calls that wait. `closed` is set between the two, so that a call
    /// that registers meanwhile either sees it or is failed here with the others.
    fn end(&self) {
        let handler = {
            let mut slot = relock(&self.on_close);
            slot.ended = true;
            slot.handler.take()
        };
        if let Some(handler) = handler {
            handler();
        }
        self.closed.store(true, Ordering::SeqCst);
        let pending: Vec<Sender<RpcReply>> =
            relock(&self.pending).drain().map(|(_, tx)| tx).collect();
        for tx in pending {
            let _ = tx.send(RpcReply::Closed);
        }
    }

    /// One event of the transport, on its reader thread.
    fn handle(&self, event: TransportEvent) {
        match event {
            TransportEvent::Message(message) => self.handle_message(&message),
            TransportEvent::Error(_) => {}
            TransportEvent::Closed => self.end(),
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
        let Some(transport) = self.transport.get().and_then(WeakTransport::upgrade) else {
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
            network: None,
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
                Some("fetch failed".to_string()),
                Some(McpServerFailureKind::NetworkUnreachable),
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

    /// The SDK's `Protocol._onclose` (`shared/protocol.js` 248 to 269) runs `onclose`, where the
    /// original's adapter sets the status (`index.ts` 1621 to 1631), and only then fails the
    /// calls that wait. The close handler stands at a gate here: while it does, no waiting call
    /// may have its answer.
    #[test]
    fn a_lost_connection_is_recorded_before_a_waiting_call_fails() {
        const ROUNDS: usize = 200;
        let limit = Duration::from_secs(20);
        let never = CancelToken::new();
        let mut answered_early = 0;
        for round in 0..ROUNDS {
            let state = Arc::new(RpcState::default());
            let (tx, rx) = mailbox::<RpcReply>();
            relock(&state.pending).insert(1, tx);
            let (entered, handler_entered) = std::sync::mpsc::channel();
            let (open_gate, gate) = std::sync::mpsc::channel::<()>();
            state.set_on_close(Box::new(move || {
                let _ = entered.send(());
                let _ = gate.recv_timeout(limit);
            }));
            let reader = {
                let state = state.clone();
                std::thread::spawn(move || state.handle(TransportEvent::Closed))
            };
            handler_entered.recv_timeout(limit).expect("the handler");
            let early = rx.try_recv();
            answered_early += usize::from(early.is_some());
            // A call that starts while the handler runs is failed as well.
            let (late_tx, late) = mailbox::<RpcReply>();
            relock(&state.pending).insert(2, late_tx);
            open_gate.send(()).expect("the gate");
            reader.join().expect("the reader thread");
            if early.is_none() {
                let answer = rx.recv_timeout(limit, &never).expect("no cancel");
                assert!(matches!(answer, Some(RpcReply::Closed)), "round {round}");
                let answer = late.recv_timeout(limit, &never).expect("no cancel");
                assert!(matches!(answer, Some(RpcReply::Closed)), "round {round}");
            }
        }
        assert_eq!(
            answered_early, 0,
            "calls answered before the status was set, of {ROUNDS}"
        );
    }

    /// A close handler that arrives while the connection closes runs exactly once, whichever
    /// comes first.
    #[test]
    fn a_close_handler_set_during_the_close_runs_once() {
        for round in 0..200 {
            let state = Arc::new(RpcState::default());
            let start = Arc::new(std::sync::Barrier::new(2));
            let runs = Arc::new(AtomicI64::new(0));
            let reader = {
                let (state, start) = (state.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    state.handle(TransportEvent::Closed);
                })
            };
            start.wait();
            let counted = runs.clone();
            state.set_on_close(Box::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }));
            reader.join().expect("the reader thread");
            assert_eq!(runs.load(Ordering::SeqCst), 1, "round {round}");
        }
    }

    /// A server that dies with no call waiting ends as disconnected all the same.
    #[test]
    fn a_server_that_closes_without_a_waiting_call_is_disconnected() {
        let dir = scratch("quiet-close");
        let env: EnvRecord = std::env::vars()
            .filter(|(key, _)| key == "PATH")
            .chain([("HOME".to_string(), dir.display().to_string())])
            .collect();
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions {
            client_name: "polybius".to_string(),
            client_version: "9.9.9".to_string(),
            env,
            network: None,
            working_directory: Some(dir.display().to_string()),
        });
        adapter
            .connect_configured_servers(
                &[("quiet".to_string(), stdio(&dir, &["small"], json!({})))],
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("a snapshot");
        let status = || {
            let statuses = adapter.status().expect("statuses");
            statuses.get("quiet").cloned().expect("a status")
        };
        assert_eq!(status().status, McpServerStatusKind::Connected);
        let server = spawned(&dir.join("server.log"))[0];
        let killed = std::process::Command::new("kill")
            .args(["-9", &server.to_string()])
            .status()
            .expect("kill runs");
        assert!(killed.success());
        let started = Instant::now();
        while status().status == McpServerStatusKind::Connected
            && started.elapsed() < Duration::from_secs(20)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let after = status();
        assert_eq!(
            (after.status, after.error.as_deref(), after.failure_kind),
            (
                McpServerStatusKind::Disconnected,
                Some("MCP server connection closed unexpectedly"),
                Some(McpServerFailureKind::UnexpectedDisconnect)
            )
        );
        adapter.close().expect("closed");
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

    // ---- remote servers: a server of the test on 127.0.0.1 (MCP over streamable HTTP and
    // over SSE, and an OAuth authorization server), no browser (a fake opener calls the
    // callback URL), the credential store in a scratch directory.

    use zc_net::server::{IncomingRequest, ResponseWriter, Server};

    type RemoteSeen = Arc<Mutex<Vec<String>>>;

    struct RemoteServer {
        base: String,
        seen: RemoteSeen,
        cancel: CancelToken,
    }

    impl Drop for RemoteServer {
        fn drop(&mut self) {
            self.cancel.cancel(CancelReason::Shutdown);
        }
    }

    fn rpc_answer(msg: &Value) -> Option<Value> {
        let id = msg.get("id")?.clone();
        let result = match msg["method"].as_str() {
            Some("initialize") => {
                json!({"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "remote", "version": "1"}})
            }
            Some("tools/list") => {
                json!({"tools": [{"name": "echo", "description": "Echo", "inputSchema": {"type": "object"}}]})
            }
            Some("tools/call") => {
                json!({"content": [{"type": "text", "text": format!("echo {}", msg["params"]["arguments"]["text"].as_str().unwrap_or_default())}]})
            }
            _ => json!({}),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// An MCP server over streamable HTTP at `/mcp` that wants `Bearer granted` when `oauth`,
    /// an authorization server, and an MCP server over SSE at `/sse` + `/messages`.
    fn remote_server(oauth: bool) -> RemoteServer {
        let server = Server::bind(("127.0.0.1", 0)).expect("bind");
        let base = format!("http://127.0.0.1:{}", server.local_addr().port());
        let seen: RemoteSeen = Arc::default();
        let pushes: RemoteSeen = Arc::default();
        let cancel = CancelToken::new();
        let (s, b) = (seen.clone(), base.clone());
        let handler = move |req: &mut IncomingRequest<'_>, w: &mut ResponseWriter<'_>| {
            let body = String::from_utf8_lossy(&req.read_body_all()?).into_owned();
            let auth = req.header("authorization").unwrap_or_default().to_string();
            relock(&s).push(format!("{} {} auth={auth}", req.method, req.path()));
            let msg: Value = serde_json::from_str(&body).unwrap_or_default();
            match (req.method.as_str(), req.path()) {
                ("POST", "/mcp") => {
                    if oauth && auth != "Bearer granted" {
                        w.status(401);
                        w.header(
                            "www-authenticate",
                            &format!("Bearer resource_metadata=\"{b}/.well-known/oauth-protected-resource\""),
                        );
                        return w.send("unauthorized");
                    }
                    match rpc_answer(&msg) {
                        None => {
                            w.status(202);
                            w.send(b"")
                        }
                        Some(answer) if msg["method"] == "tools/list" => {
                            w.status(200);
                            w.header("content-type", "text/event-stream");
                            w.send(format!("id: 1\ndata: {answer}\n\n"))
                        }
                        Some(answer) => {
                            w.status(200);
                            w.header("mcp-session-id", "remote-session");
                            w.send_json(&answer)
                        }
                    }
                }
                ("GET", "/mcp") => {
                    w.status(405);
                    w.send(b"")
                }
                ("GET", "/sse") => {
                    w.status(200);
                    w.header("content-type", "text/event-stream");
                    w.start_stream()?;
                    w.write_chunk(b"event: endpoint\ndata: /messages?sid=1\n\n")?;
                    for _ in 0..500 {
                        let lines: Vec<String> = std::mem::take(&mut *relock(&pushes));
                        for line in lines {
                            w.write_chunk(line.as_bytes())?;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    w.finish()
                }
                ("POST", "/messages") => {
                    if let Some(answer) = rpc_answer(&msg) {
                        relock(&pushes).push(format!("data: {answer}\n\n"));
                    }
                    w.status(202);
                    w.send("Accepted")
                }
                ("GET", "/.well-known/oauth-protected-resource") => {
                    w.status(200);
                    w.send_json(
                        &json!({"resource": format!("{b}/mcp"), "authorization_servers": [b]}),
                    )
                }
                ("GET", "/.well-known/oauth-authorization-server") => {
                    w.status(200);
                    w.send_json(&json!({"issuer": b, "authorization_endpoint": format!("{b}/authorize"), "token_endpoint": format!("{b}/token"), "registration_endpoint": format!("{b}/register"), "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"]}))
                }
                ("POST", "/register") => {
                    w.status(201);
                    w.send_json(&json!({"client_id": "remote-client"}))
                }
                ("POST", "/token") => {
                    w.status(200);
                    w.send_json(&json!({"access_token": "granted", "token_type": "Bearer", "refresh_token": "r", "expires_in": 3600}))
                }
                _ => {
                    w.status(404);
                    w.send(b"")
                }
            }
        };
        let c = cancel.clone();
        std::thread::spawn(move || {
            let _ = server.serve(handler, &c);
        });
        RemoteServer { base, seen, cancel }
    }

    fn remote_config(kind: &str, url: &str) -> McpServerConfig {
        serde_json::from_value(json!({"type": kind, "url": url, "timeoutMs": 5000}))
            .expect("config")
    }

    fn scratch_store(tag: &str) -> Arc<dyn McpOAuthCredentialStore> {
        use crate::auth::shared_credentials::{
            SharedZCodeCredentialStoreOptions, create_shared_zcode_credential_store,
        };
        let dir = std::env::current_exe()
            .expect("exe")
            .with_file_name(format!("mcp-remote-{tag}-{}", std::process::id()));
        Arc::new(create_shared_zcode_credential_store(
            &SharedZCodeCredentialStoreOptions {
                base_dir: Some(dir.to_string_lossy().into_owned()),
                env: [("ZCODE_CREDENTIAL_SECRET".to_string(), "t".to_string())].into(),
                home: dir.to_string_lossy().into_owned(),
                ..Default::default()
            },
        ))
    }

    /// The fake browser: follows the authorization URL's redirect_uri with a code and the state.
    fn fake_opener(opened: Arc<Mutex<Vec<String>>>) -> McpOAuthAuthorizationCallback {
        Arc::new(move |context| {
            relock(&opened).push(context.authorization_url.clone());
            let url = zc_net::url::Url::parse(&context.authorization_url).expect("URL");
            let pairs = url.query_pairs();
            let get = |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| n == k)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            let target = format!(
                "{}?code=c1&state={}",
                get("redirect_uri"),
                zc_net::url::encode_uri_component(&get("state"))
            );
            std::thread::spawn(move || {
                let client = zc_net::client::Client::new(Default::default());
                let _ = client.send(
                    zc_net::client::Request::get(
                        zc_net::url::Url::parse(&target).expect("callback"),
                    ),
                    &CancelToken::new(),
                );
            });
            Ok(())
        })
    }

    #[test]
    fn a_remote_http_server_connects_after_oauth_and_calls_a_tool() {
        let server = remote_server(true);
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions::default());
        let opened: Arc<Mutex<Vec<String>>> = Arc::default();
        let store = scratch_store("oauth");
        adapter.set_remote_options(McpRemoteOptions {
            credential_store: Some(store.clone()),
            open_authorization_url: Some(fake_opener(opened.clone())),
            ..Default::default()
        });
        let config = remote_config("http", &format!("{}/mcp", server.base));
        let status = adapter
            .connect_server(
                "remote",
                &config,
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("status");
        assert_eq!(
            (status.status, status.tool_count, status.error.clone()),
            (McpServerStatusKind::Connected, 1, None),
            "{:?}",
            relock(&server.seen)
        );
        assert_eq!(status.transport, McpServerTransportType::Http);
        assert_eq!(relock(&opened).len(), 1);
        assert!(relock(&opened)[0].starts_with(&format!("{}/authorize?", server.base)));
        let result = adapter
            .call_tool(
                &request("remote", "echo", json!({"text": "hi"})),
                &McpCallToolOptions::default(),
                &CancelToken::new(),
            )
            .expect("call");
        assert_eq!(text_of(&result), "echo hi");
        let seen = relock(&server.seen).clone();
        assert!(seen.iter().any(|s| s == "POST /mcp auth="), "{seen:?}");
        assert!(seen.iter().any(|s| s == "POST /token auth="), "{seen:?}");
        assert!(
            seen.iter()
                .filter(|s| *s == "POST /mcp auth=Bearer granted")
                .count()
                >= 4,
            "{seen:?}"
        );
        // A second adapter finds the published credentials: no browser.
        let again = create_mcp_adapter(CreateMcpAdapterOptions::default());
        let opened_again: Arc<Mutex<Vec<String>>> = Arc::default();
        again.set_remote_options(McpRemoteOptions {
            credential_store: Some(store),
            open_authorization_url: Some(fake_opener(opened_again.clone())),
            ..Default::default()
        });
        let status = again
            .connect_server(
                "remote",
                &config,
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("status");
        assert_eq!(status.status, McpServerStatusKind::Connected);
        assert!(relock(&opened_again).is_empty());
        adapter.close().expect("close");
        again.close().expect("close");
    }

    #[test]
    fn a_remote_server_asking_for_oauth_without_an_opener_fails_as_authorization() {
        let server = remote_server(true);
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions::default());
        adapter.set_remote_options(McpRemoteOptions {
            credential_store: Some(scratch_store("no-opener")),
            ..Default::default()
        });
        let config = remote_config("http", &format!("{}/mcp", server.base));
        let status = adapter
            .connect_server(
                "remote",
                &config,
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("status");
        assert_eq!(
            (status.status, status.failure_kind, status.error.as_deref()),
            (
                McpServerStatusKind::Failed,
                Some(McpServerFailureKind::OauthAuthorizationFailed),
                Some("MCP server remote requires interactive OAuth authorization (no_credentials)")
            )
        );
        adapter.close().expect("close");
    }

    #[test]
    fn a_remote_sse_server_connects_and_calls_a_tool() {
        let server = remote_server(false);
        let adapter = create_mcp_adapter(CreateMcpAdapterOptions::default());
        adapter.set_remote_options(McpRemoteOptions {
            credential_store: Some(scratch_store("sse")),
            ..Default::default()
        });
        let config = remote_config("sse", &format!("{}/sse", server.base));
        let status = adapter
            .connect_server(
                "legacy",
                &config,
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("status");
        assert_eq!(
            (status.status, status.tool_count, status.transport),
            (
                McpServerStatusKind::Connected,
                1,
                McpServerTransportType::Sse
            ),
            "{status:?}"
        );
        let result = adapter
            .call_tool(
                &request("legacy", "echo", json!({"text": "sse"})),
                &McpCallToolOptions::default(),
                &CancelToken::new(),
            )
            .expect("call");
        assert_eq!(text_of(&result), "echo sse");
        adapter.close().expect("close");
    }

    /// The rows of createMcpAdapterConnectionPool, recorded with bun (they hold no error text).
    const POOL_ROWS: &str = include_str!("../../../../lanes/t23/mcp_adapter_pool_probe.out");

    fn pool_row(case: &str) -> Value {
        POOL_ROWS
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .find(|row| row["case"] == case)
            .expect("the case")
    }

    type PoolLines = Arc<Mutex<Vec<Value>>>;

    /// Keeps the lines of the pool's log; the length of a time is `N`, as in the rows.
    struct PoolLog(PoolLines);

    impl PoolLog {
        fn push(&self, level: &str, message: &str, context: Option<&LogContext>) {
            let mut context = serde_json::to_value(context).expect("a context");
            if let Some(duration) = context.get_mut("durationMs") {
                *duration = json!("N");
            }
            relock(&self.0).push(json!([level, message, context]));
        }
    }

    use zc_contracts::logging::logger::{LogContext, Logger};

    impl Logger for PoolLog {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.push("debug", message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.push("info", message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.push("warn", message, context);
        }
        fn error(
            &self,
            message: &str,
            _: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.push("error", message, context);
        }
        fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
            Arc::new(PoolLog(self.0.clone()))
        }
    }

    fn not_enabled_server() -> McpServerConfig {
        serde_json::from_value(
            json!({"type": "stdio", "command": "never-started", "enabled": false}),
        )
        .expect("a configuration")
    }

    #[test]
    fn pooled_adapters_are_built_as_the_rows_say() {
        let in_directory = |directory: &str| CreateMcpAdapterOptions {
            working_directory: Some(directory.to_string()),
            ..Default::default()
        };
        let named = CreateMcpAdapterOptions {
            client_name: "name".to_string(),
            client_version: "1.2.3".to_string(),
            env: EnvRecord::from([("A", "1"), ("B", "2")].map(|(k, v)| (k.into(), v.into()))),
            network: None,
            working_directory: None,
        };
        let cases = [
            ("no-options", CreateMcpAdapterOptions::default(), vec![None]),
            (
                "lease-directory",
                in_directory("/options"),
                vec![Some("/lease")],
            ),
            ("options-directory", in_directory("/options"), vec![None]),
            (
                "empty-lease-directory",
                in_directory("/options"),
                vec![Some("")],
            ),
            ("client-and-env", named, vec![Some("/a"), Some("/b")]),
        ];
        let mut failed = Vec::new();
        for (case, options, directories) in cases {
            let built: Vec<Value> = directories
                .into_iter()
                .map(|directory| {
                    let built = pooled_adapter_options(&options, directory.map(str::to_string));
                    // An empty name, version or environment is an absent one in this port.
                    let or = |text: &str, default: &str| {
                        let text = if text.is_empty() { default } else { text };
                        text.to_string()
                    };
                    json!([
                        or(&built.client_name, "zcode"),
                        or(&built.client_version, "0.0.0"),
                        (!built.env.is_empty()).then_some(built.env),
                        built.working_directory,
                    ])
                })
                .collect();
            let row = pool_row(case);
            let expected: Vec<Value> = row["adapters"]
                .as_array()
                .expect("adapters")
                .iter()
                .map(|a| {
                    json!([
                        a["clientName"],
                        a["clientVersion"],
                        a["env"],
                        a["workingDirectory"]
                    ])
                })
                .collect();
            if built != expected {
                failed.push(case);
            }
        }
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// The pool gets the logger and the telemetry, and its adapters are those of this file: the
    /// server is not enabled, so no program is started.
    #[test]
    fn the_adapter_pool_hands_over_its_logger_and_telemetry() {
        let lines = PoolLines::default();
        let clock: Arc<dyn zc_rt::Clock> = Arc::new(zc_rt::SystemClock::new());
        let telemetry = create_mcp_telemetry_tracker(CreateMcpTelemetryTrackerOptions {
            arch: None,
            id_salt: "salt".to_string(),
            clock: clock.clone(),
            on_event: Arc::new(|_| {}),
            platform: None,
            random_id: None,
            on_resource_samples: None,
            process_probe: None,
            logical_cpu_count: None,
            total_memory_gb: None,
            timer: None,
        });
        let pool = create_mcp_adapter_connection_pool(McpAdapterConnectionPoolOptions {
            adapter: CreateMcpAdapterOptions::default(),
            logger: Some(Arc::new(PoolLog(lines.clone()))),
            telemetry: Some(telemetry.clone()),
            clock,
        });
        let lease = pool.acquire_lease(Some("L"), Some("s1")).expect("a lease");
        let status = lease
            .connect_server(
                "one",
                &not_enabled_server(),
                &McpConnectOptions::default(),
                &CancelToken::new(),
            )
            .expect("a status");
        let mut status = serde_json::to_value(status).expect("a status");
        status["updatedAt"] = json!("T");
        let open = serde_json::to_value(pool.stats()).expect("counts");
        let id = relock(&lines)
            .first()
            .and_then(|line| line[2]["mcpConnectionId"].as_str().map(str::to_string))
            .unwrap_or_default();
        let known = telemetry.record_process_started(&id, 7).is_some();
        // A recorded process would keep the connection known past the close of the pool.
        telemetry.record_process_closed(&id);
        pool.close();
        let closed = serde_json::to_value(pool.stats()).expect("counts");
        let still_known = telemetry.record_process_started(&id, 7).is_some();
        let text = Value::Array(relock(&lines).clone()).to_string();
        let logged: Value = if id.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text.replace(&id, "ID1")).expect("JSON")
        };
        let (disabled, told) = (pool_row("not-enabled"), pool_row("logger-and-telemetry"));
        let cases = [
            ("the status of the adapter", status == disabled["status"]),
            ("the open pool", open == disabled["stats"]),
            ("the closed pool", closed == disabled["closed"]),
            ("the lines of the log", logged == told["lines"]),
            ("the telemetry knows the connection", known),
            ("the telemetry forgets it at the close", !still_known),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}, logged: {logged}");
    }

    use crate::mcp::telemetry::{CreateMcpTelemetryTrackerOptions, create_mcp_telemetry_tracker};

    /// The rows of `createTransport` for a stdio server (lanes/t23/mcp_network_probe.ts, bun).
    const NETWORK_ROWS: &str = include_str!("../../../../lanes/t23/mcp_network_probe.out");

    #[test]
    fn stdio_environments_are_as_the_rows_say() {
        let mut failed = Vec::new();
        for line in NETWORK_ROWS.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            let record = |value: &Value| -> EnvRecord {
                serde_json::from_value(value.clone()).expect("an environment")
            };
            let env = record(&row["env"]);
            let setting = |name: &str| row["network"][name].as_str().map(str::to_string);
            let network = row["network"].is_object().then(|| NetworkEgressEnvPolicy {
                ca_cert_file: setting("caCertFile"),
                http_proxy: setting("httpProxy"),
                no_proxy: setting("noProxy"),
            });
            let mut config = json!({"type": "stdio", "command": "never-started"});
            let mut built = build_mcp_stdio_env(&McpNetworkEnvOptions {
                env: env.clone(),
                network: network.clone(),
            });
            if row["serverEnv"].is_object() {
                config["env"] = row["serverEnv"].clone();
                built.extend(record(&row["serverEnv"]));
            }
            let answer = record(&row["answer"]);
            if built != answer {
                failed.push(format!("{case}: build_mcp_stdio_env"));
            }
            let adapter = create_mcp_adapter(CreateMcpAdapterOptions {
                env,
                network,
                ..Default::default()
            });
            let config: McpServerConfig = serde_json::from_value(config).expect("a configuration");
            let McpServerConfig::Stdio(stdio) = &config else {
                panic!("{case}: no stdio server");
            };
            let given: EnvRecord = adapter
                .stdio_parameters(stdio, None)
                .env
                .into_iter()
                .collect();
            if given != answer {
                let lacks: Vec<&String> = answer
                    .keys()
                    .filter(|key| !given.contains_key(*key))
                    .collect();
                let more: Vec<&String> = given
                    .keys()
                    .filter(|key| !answer.contains_key(*key))
                    .collect();
                failed.push(format!("{case}: the adapter lacks {lacks:?}, has {more:?}"));
            }
        }
        assert!(failed.is_empty(), "failed:\n{}", failed.join("\n"));
    }

    /// The first request of the original's remote transports (lanes/t23/mcp_fetch_probe.ts, bun).
    const FETCH_ROWS: &str = include_str!("../../../../lanes/t23/mcp_fetch_probe.out");

    /// What stands around those requests: an https server, a proxy that refuses, a redirect, the
    /// token provider (lanes/t23/mcp_fetch_node_probe.mjs, node; 24.14.0 is not measured).
    const FETCH_NODE_ROWS: &str = include_str!("../../../../lanes/t23/mcp_fetch_node_probe.out");

    /// Reads one request, answers it as the servers of the probes do and gives what they write
    /// down; nothing for a stream that is no HTTP request.
    fn answer_probe_request(
        stream: &mut std::net::TcpStream,
        at: &str,
        mode: &Value,
        origin: &str,
    ) -> Option<Value> {
        use std::io::{Read, Write};
        stream.set_nonblocking(false).ok()?;
        let limit = Some(Duration::from_millis(500));
        stream.set_read_timeout(limit).ok()?;
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        let (head, headers) = loop {
            let length = stream.read(&mut buffer).ok().filter(|length| *length > 0)?;
            bytes.extend_from_slice(&buffer[..length]);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let headers: HashMap<String, String> = head
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
                .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_string()))
                .collect();
            let expected = headers
                .get("content-length")
                .and_then(|length| length.parse().ok())
                .unwrap_or(0);
            if body.len() >= expected {
                break (head.to_string(), headers);
            }
        };
        let line = head.lines().next().unwrap_or_default();
        let note = json!({
            "at": at,
            "line": line,
            "proxyAuthorization": headers.contains_key("proxy-authorization"),
            "bearer": headers.get("authorization"),
        });
        let address = line.split(' ').nth(1).unwrap_or_default();
        let path = address.strip_prefix(origin).unwrap_or(address);
        let (status, extra, body) = if at == "PROXY" && mode == "close" {
            return Some(note);
        } else if at == "PROXY" && mode.is_u64() {
            let tunnel = line.starts_with("CONNECT ");
            let body = if tunnel { "" } else { "refused by the proxy" };
            (mode.to_string(), String::new(), body.to_string())
        } else if path == "/redirect" {
            ("307".into(), "Location: /moved\r\n".into(), String::new())
        } else if path.starts_with("/.well-known/oauth-protected-resource") {
            let body = json!({
                "resource": format!("{origin}/mcp"), "authorization_servers": [origin]
            });
            ("200".into(), String::new(), body.to_string())
        } else if path.starts_with("/.well-known/oauth-authorization-server") {
            let body = json!({
                "issuer": origin,
                "authorization_endpoint": format!("{origin}/authorize"),
                "token_endpoint": format!("{origin}/token"),
                "response_types_supported": ["code"],
                "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["none"],
            });
            ("200".into(), String::new(), body.to_string())
        } else if path == "/token" {
            let body = json!({
                "access_token": "second", "token_type": "Bearer", "refresh_token": "r2",
                "expires_in": 3600
            });
            ("200".into(), String::new(), body.to_string())
        } else {
            ("404".into(), String::new(), String::new())
        };
        let answer = format!(
            "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\n{extra}\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(answer.as_bytes());
        Some(note)
    }

    /// Runs `work` for one row while two listeners on 127.0.0.1 stand for the server and the
    /// proxy of the probes; `work` gets the row with real ports and the server's origin. Gives
    /// that row, the requests in their order and what `work` gave.
    ///
    /// The server that is gone is a port on which nothing ever listens and which stays taken for
    /// the whole row: the near end of a connection. A listener that was dropped can live on in a
    /// child that was forked while it was open, until that child's exec, and accept a dial. That
    /// this made the test fail now and then is read from the code, not shown; the port here refuses
    /// a dial whatever the cause was.
    fn with_probe_servers<T>(
        line: &str,
        work: impl FnOnce(&Value, &str) -> T,
    ) -> (Value, Vec<Value>, T) {
        use std::net::{TcpListener, TcpStream};
        let [target, proxy] = ["TARGET", "PROXY"].map(|at| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
            listener.set_nonblocking(true).expect("nonblocking");
            let port = listener.local_addr().expect("an address").port();
            (at, listener, port)
        });
        // Both ends live to the end of the row: without its far end the connection would break and
        // give the port back.
        let far = TcpListener::bind("127.0.0.1:0").expect("a listener");
        let near = TcpStream::connect(far.local_addr().expect("an address")).expect("a stream");
        let gone = near.local_addr().expect("an address").port();
        let mut line = line.to_string();
        for (at, port) in [("TARGET", target.2), ("PROXY", proxy.2), ("GONE", gone)] {
            line = line.replace(&format!("127.0.0.1:{at}"), &format!("127.0.0.1:{port}"));
        }
        let row: Value = serde_json::from_str(&line).expect("a row");
        let origin = format!("http://127.0.0.1:{}", target.2);
        let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
        let done = Arc::new(AtomicBool::new(false));
        let server = {
            let (seen, done) = (seen.clone(), done.clone());
            let (mode, origin) = (row["mode"].clone(), origin.clone());
            zc_rt::registry::spawn("mcp-fetch-rows", move || {
                let limit = Instant::now() + Duration::from_secs(10);
                while !done.load(Ordering::SeqCst) && Instant::now() < limit {
                    for (at, listener, _) in [&target, &proxy] {
                        if let Ok((mut stream, _)) = listener.accept()
                            && let Some(note) =
                                answer_probe_request(&mut stream, at, &mode, &origin)
                        {
                            relock(&seen).push(note);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        let given = work(&row, &origin);
        done.store(true, Ordering::SeqCst);
        server.join().expect("the listeners end");
        let requests = relock(&seen).clone();
        (row, requests, given)
    }

    /// The adapter of a row: its environment and its network settings.
    fn adapter_of_row(row: &Value) -> Arc<McpAdapter> {
        let setting = |name: &str| row["network"][name].as_str().map(str::to_string);
        create_mcp_adapter(CreateMcpAdapterOptions {
            env: serde_json::from_value(row["env"].clone()).expect("an environment"),
            network: row["network"].is_object().then(|| NetworkEgressEnvPolicy {
                ca_cert_file: setting("caCertFile"),
                http_proxy: setting("httpProxy"),
                no_proxy: setting("noProxy"),
            }),
            ..Default::default()
        })
    }

    #[test]
    fn the_first_request_of_a_remote_server_goes_where_the_originals_goes() {
        let mut differing = Vec::new();
        for line in FETCH_ROWS.lines() {
            let (row, requests, ()) = with_probe_servers(line, |row, origin| {
                let config: McpServerConfig = serde_json::from_value(json!({
                    "type": row["type"], "url": format!("{origin}/mcp"),
                    "headers": {"Authorization": "Bearer fixture"}, "timeoutMs": 5000
                }))
                .expect("a configuration");
                let options = McpConnectOptions::default();
                let cancel = CancelToken::new();
                let _ = adapter_of_row(row).connect_server("one", &config, &options, &cancel);
            });
            let first = requests.first().cloned().unwrap_or(Value::Null);
            if (&first["at"], &first["line"]) != (&row["first"]["at"], &row["first"]["line"]) {
                differing.push(format!("{} {}: {first}", row["case"], row["type"]));
            }
        }
        assert!(differing.is_empty(), "differing:\n{}", differing.join("\n"));
    }

    /// Every request with its bearer token and the text of the failure, over the options that
    /// the adapter gives its own transports.
    #[test]
    fn a_remote_transport_behind_a_proxy_asks_and_fails_as_the_originals() {
        let mut differing = Vec::new();
        let store = scratch_store("fetch-rows");
        for line in FETCH_NODE_ROWS.lines() {
            let (row, requests, message) = with_probe_servers(line, |row, _| {
                let url = row["url"].as_str().expect("an address");
                let mut config = json!({"type": row["type"], "url": url});
                if row["refresh"] == true {
                    config["oauth"] = json!({"type": "authorization_code", "clientId": "fixture"});
                } else {
                    config["headers"] = json!({"Authorization": "Bearer fixture"});
                }
                let config: McpServerConfig =
                    serde_json::from_value(config).expect("a configuration");
                let oauth = resolve_authorization_code_oauth_config(&config);
                if let Some(oauth) = &oauth {
                    let prefix = create_credential_key_prefix("one", url, oauth);
                    let client = json!({"client_id": "fixture"});
                    let tokens = json!({
                        "access_token": "first", "token_type": "Bearer", "refresh_token": "r1",
                        "expires_in": 1
                    });
                    let record = json!({
                        "client_information": client, "expires_at": 1, "generation": "first",
                        "obtained_at": 0, "published_by": "fixture", "tokens": tokens, "version": 2
                    });
                    let entries = [
                        ("authorization_credentials", record),
                        ("client_information", client),
                        ("tokens", tokens),
                    ]
                    .map(|(key, value)| (format!("{prefix}:{key}"), value.to_string()));
                    store.save_many(&entries).expect("a stored credential");
                }
                let (url, options) = adapter_of_row(row).remote_transport_options(
                    "one",
                    &config,
                    oauth.as_ref().map(|oauth| (oauth, &store)),
                );
                let listener: TransportListener = Arc::new(|_| {});
                let end = if row["type"] == "sse" {
                    let limit = Duration::from_secs(5);
                    SseClientTransport::start(&url, options, listener, limit).map(|it| it.close())
                } else {
                    let transport = StreamableHttpClientTransport::start(&url, options, listener)
                        .expect("a transport");
                    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
                    let end = transport.send(&ping);
                    transport.close();
                    end
                };
                end.err().map(|error| error.message())
            });
            let case = format!("{} {}", row["case"], row["type"]);
            if Value::from(requests.clone()) != row["requests"] {
                let lines: Vec<&Value> = requests.iter().map(|it| &it["line"]).collect();
                differing.push(format!("{case}: the requests {lines:?}"));
            }
            if message.as_deref() != row["end"]["message"].as_str() {
                differing.push(format!("{case}: the text {message:?}"));
            }
        }
        let directory = std::env::current_exe()
            .expect("exe")
            .with_file_name(format!("mcp-remote-fetch-rows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(directory);
        assert!(differing.is_empty(), "differing:\n{}", differing.join("\n"));
    }

    /// A connection that is accepted and then ends (lanes/t23/mcp_reset_node_probe.out, recorded
    /// under node; node 24.14.0 is not measured). A listener without `unsafe` resets only a socket
    /// that holds unread bytes, so the 8 rows of "reset at once" are counted and not played: no
    /// run of the port against such a reset stands. The port can hear one at its read and not at
    /// its write, by timing. Their texts are tested by hand beside the functions that make them.
    #[test]
    fn a_connection_that_ends_is_told_as_the_original_tells_it() {
        use std::io::Read;
        use std::net::{Shutdown, TcpListener};
        let rows = include_str!("../../../../lanes/t23/mcp_reset_node_probe.out");
        let mut differing = Vec::new();
        let (mut played, mut not_played) = (0, 0);
        for line in rows.lines() {
            let listeners = [(); 2].map(|()| TcpListener::bind("127.0.0.1:0").expect("a listener"));
            let mut line = line.to_string();
            for (at, listener) in ["TARGET", "PROXY"].into_iter().zip(&listeners) {
                listener.set_nonblocking(true).expect("nonblocking");
                let port = listener.local_addr().expect("an address").port();
                line = line.replace(&format!("127.0.0.1:{at}"), &format!("127.0.0.1:{port}"));
            }
            let row: Value = serde_json::from_str(&line).expect("a row");
            let mode = row["mode"].as_str().expect("a mode").to_string();
            if mode == "reset at once" {
                not_played += 1;
                continue;
            }
            played += 1;
            let done = Arc::new(AtomicBool::new(false));
            let server = {
                let done = done.clone();
                zc_rt::registry::spawn("mcp-reset-rows", move || {
                    let limit = Instant::now() + Duration::from_secs(10);
                    while !done.load(Ordering::SeqCst) && Instant::now() < limit {
                        for listener in &listeners {
                            let Ok((mut stream, _)) = listener.accept() else {
                                continue;
                            };
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                            let mut buffer = [0u8; 65536];
                            if mode.starts_with("reset") {
                                // Dropped with unread bytes: a reset.
                                let _ = stream.peek(&mut buffer);
                                continue;
                            }
                            if mode == "close after the request" {
                                let _ = stream.read(&mut buffer);
                            }
                            // A true end: what the client still sends is read before the drop.
                            let _ = stream.shutdown(Shutdown::Write);
                            while matches!(stream.read(&mut buffer), Ok(count) if count > 0) {}
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                })
            };
            let url = row["url"].as_str().expect("an address");
            let config: McpServerConfig = serde_json::from_value(json!({
                "type": row["type"], "url": url, "headers": {"Authorization": "Bearer fixture"}
            }))
            .expect("a configuration");
            let (url, options) =
                adapter_of_row(&row).remote_transport_options("one", &config, None);
            let listener: TransportListener = Arc::new(|_| {});
            let end = if row["type"] == "sse" {
                let limit = Duration::from_secs(5);
                SseClientTransport::start(&url, options, listener, limit).map(|it| it.close())
            } else {
                let transport = StreamableHttpClientTransport::start(&url, options, listener)
                    .expect("a transport");
                let end = transport.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
                transport.close();
                end
            };
            done.store(true, Ordering::SeqCst);
            server.join().expect("the listeners end");
            let ours = end.err().map(|error| error.message());
            let theirs = row["ends"][0]["message"].as_str();
            if ours.as_deref() != theirs {
                differing.push(format!(
                    "{} | {} | {} | ours {ours:?} | theirs {theirs:?}",
                    row["type"], row["case"], row["mode"]
                ));
            }
        }
        let count = differing.len();
        assert!(differing.is_empty(), "{count}:\n{}", differing.join("\n"));
        assert_eq!((played, not_played), (24, 8));
    }

    /// No original has these texts: a failure names the case, never the invented secret.
    #[test]
    fn the_debug_texts_of_adapter_options_hold_no_secret() {
        let options = CreateMcpAdapterOptions {
            client_name: "name".to_string(),
            client_version: "1".to_string(),
            env: EnvRecord::from([("TOKEN".to_string(), "invented-env".to_string())]),
            network: Some(crate::mcp::network::NetworkEgressEnvPolicy {
                http_proxy: Some("http://user:invented-password@127.0.0.1:1".to_string()),
                ..Default::default()
            }),
            working_directory: Some("/w".to_string()),
        };
        let without = format!("{:?}", CreateMcpAdapterOptions::default());
        let options = format!("{options:?}");
        let input = crate::mcp::pool::CreateMcpAdapterForPoolInput {
            connection_context: crate::mcp::pool::McpConnectionContext {
                mcp_connection_id: "id".to_string(),
                mcp_isolation: zc_contracts::interfaces::mcp_port::McpServerIsolation::Session,
                session_id: None,
                workspace_key: None,
            },
            config: serde_json::from_value(json!({
                "type": "stdio", "command": "run", "args": ["--key=invented-argument"],
                "env": {"TOKEN": "invented-value"}
            }))
            .expect("a configuration"),
            server_name: "one".to_string(),
            working_directory: None,
        };
        let input = format!("{input:?}");
        let expected = "CreateMcpAdapterOptions { client_name: \"name\", client_version: \"1\", \
                        env: {\"TOKEN\": 12 bytes}, network: \"present\", \
                        working_directory: Some(\"/w\") }";
        let cases = [
            ("the environment", !options.contains("invented-env")),
            ("the proxy", !options.contains("invented-password")),
            ("no settings", without.contains("network: \"absent\"")),
            ("the whole text", options == expected),
            ("a pooled argument", !input.contains("invented-argument")),
            ("a pooled variable", !input.contains("invented-value")),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
