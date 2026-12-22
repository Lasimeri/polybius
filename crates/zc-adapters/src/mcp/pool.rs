//! Port of `apps/zcode-cli/packages/adapters/src/mcp/pool.ts` (571 lines): the pool of MCP
//! connections shared by leases (sessions, the settings page), with idle grace, revalidation
//! and telemetry ownership.
//!
//! Differences:
//! - Promises are blocking calls: the first lease that creates an entry connects on its own
//!   thread; every other caller of that entry waits for the same connect result (a slot with a
//!   condition variable, the port of awaiting `entry.connecting`). A revalidation in progress
//!   is shared the same way.
//! - `setTimeout(closeEntry, idleGraceMs)` is a task of the given clock that starts a registry
//!   thread to close the entry; with `idle_grace_ms <= 0` the entry closes on the releasing
//!   thread before the call returns (the probe observes the close before the next step).
//! - Optional adapter methods (`adapter.pingServer?.(...)`) are `McpPort::implements`.
//! - `Promise.all` over the configured servers is `zc_rt::par::par_try_map`; the first error
//!   in input order is returned.
//! - `toolListRevision()` answers `Some(sum)` (the lease always has the method).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value};
use zc_contracts::events::session_events::random_uuid;
use zc_contracts::interfaces::mcp_port::{
    McpAppConnection, McpAppConnectionListener, McpCallToolOptions, McpCallToolRequest,
    McpConnectOptions, McpConnectionSnapshot, McpListResourceTemplatesResult,
    McpListResourcesRequest, McpListResourcesResult, McpOptionalMethod, McpPort,
    McpReadResourceRequest, McpReadResourceResult, McpResourceSubscriptionRequest, McpServerConfig,
    McpServerConfigBase, McpServerIsolation, McpServerStatus, McpServerStatusKind,
    McpToolCallResult, McpToolDescriptor, McpUnsubscribe,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_rt::{CancelToken, Clock, Scheduled};
use zc_shared::zcode_protocol::index::{ZCodeMcpIsolation, ZCodeMcpSource};

use super::telemetry::McpTelemetryTracker;

const DEFAULT_IDLE_GRACE_MS: i64 = 30_000;

/// The input of `createAdapter`.
#[derive(Debug, Clone)]
pub struct CreateMcpAdapterForPoolInput {
    pub connection_context: McpConnectionContext,
    pub config: McpServerConfig,
    pub server_name: String,
    pub working_directory: Option<String>,
}

/// The fixed context of a pooled connection (shared by every lease of it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectionContext {
    pub mcp_connection_id: String,
    pub mcp_isolation: McpServerIsolation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_key: Option<String>,
}

/// `createAdapter(input)`.
pub type CreateMcpAdapterForPool =
    Arc<dyn Fn(CreateMcpAdapterForPoolInput) -> Arc<dyn McpPort> + Send + Sync>;

/// The options of [`create_mcp_connection_pool`].
#[derive(Clone)]
pub struct McpConnectionPoolOptions {
    pub create_adapter: CreateMcpAdapterForPool,
    pub idle_grace_ms: Option<i64>,
    pub logger: Option<Arc<dyn Logger>>,
    pub telemetry: Option<McpTelemetryTracker>,
    /// The clock of the idle grace timers.
    pub clock: Arc<dyn Clock>,
}

/// The pool's counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectionPoolStats {
    pub active_connections: usize,
    pub pending_close_connections: usize,
}

/// A one-shot result several threads wait for.
struct Slot<T: Clone> {
    value: Mutex<Option<T>>,
    ready: Condvar,
}

impl<T: Clone> Slot<T> {
    fn new() -> Arc<Self> {
        Arc::new(Slot {
            value: Mutex::new(None),
            ready: Condvar::new(),
        })
    }

    fn set(&self, value: T) {
        *self.value.lock().unwrap_or_else(|p| p.into_inner()) = Some(value);
        self.ready.notify_all();
    }

    fn wait(&self) -> T {
        let mut guard = self.value.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(value) = guard.as_ref() {
                return value.clone();
            }
            guard = self.ready.wait(guard).unwrap_or_else(|p| p.into_inner());
        }
    }
}

type Connecting = Arc<Slot<Result<McpServerStatus, PortError>>>;

struct EntryState {
    close_timer: Option<Scheduled>,
    connecting: Connecting,
    refs: Vec<String>,
    /// Concurrent liveness checks of one entry share one probe (no repeated ping or reconnect).
    revalidating: Option<Arc<Slot<()>>>,
}

struct PoolEntry {
    adapter: Arc<dyn McpPort>,
    connection_context: McpConnectionContext,
    key: String,
    server_name: String,
    state: Mutex<EntryState>,
}

impl PoolEntry {
    fn lock(&self) -> MutexGuard<'_, EntryState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

struct PoolShared {
    options: McpConnectionPoolOptions,
    idle_grace_ms: i64,
    logger: Option<Arc<dyn Logger>>,
    entries: Mutex<Vec<(String, Arc<PoolEntry>)>>,
    closed: AtomicBool,
    lease_sequence: AtomicU64,
}

/// The pool.
#[derive(Clone)]
pub struct McpConnectionPool {
    shared: Arc<PoolShared>,
}

fn now_iso() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default();
    zc_json::date::to_iso(ms)
}

fn context_map(context: &McpConnectionContext) -> Map<String, Value> {
    match serde_json::to_value(context) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

impl PoolShared {
    fn entries(&self) -> MutexGuard<'_, Vec<(String, Arc<PoolEntry>)>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn get(&self, key: &str) -> Option<Arc<PoolEntry>> {
        self.entries()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, e)| e.clone())
    }

    fn log(&self, level: &str, message: &str, event: &str, mut extra: Map<String, Value>) {
        let Some(logger) = &self.logger else { return };
        extra.insert("module".into(), "adapters.mcp.pool".into());
        let context = LogContext {
            event: Some(event.into()),
            extra,
            ..LogContext::default()
        };
        match level {
            "debug" => logger.debug(message, Some(&context)),
            "warn" => logger.warn(message, Some(&context)),
            _ => logger.info(message, Some(&context)),
        }
    }

    fn close_entry(&self, entry: &Arc<PoolEntry>) {
        let started = std::time::Instant::now();
        entry.lock().close_timer = None;
        self.entries()
            .retain(|(k, e)| !(k == &entry.key && Arc::ptr_eq(e, entry)));
        let mut extra = context_map(&entry.connection_context);
        extra.insert("mcpServerName".into(), entry.server_name.clone().into());
        match entry.adapter.close() {
            Ok(()) => {
                extra.insert(
                    "durationMs".into(),
                    (started.elapsed().as_millis() as i64).into(),
                );
                extra.insert("status".into(), "completed".into());
                self.log(
                    "info",
                    "MCP pooled connection closed",
                    "mcp.pool.connection.closed",
                    extra,
                );
            }
            Err(error) => {
                extra.insert("error".into(), error.to_string().into());
                self.log(
                    "warn",
                    "MCP pooled connection close failed",
                    "mcp.pool.connection.close.failed",
                    extra,
                );
            }
        }
        if let Some(telemetry) = &self.options.telemetry {
            telemetry.unregister_connection(&entry.connection_context.mcp_connection_id);
        }
    }

    fn schedule_close(self: &Arc<Self>, entry: &Arc<PoolEntry>) {
        if entry.lock().close_timer.is_some() {
            return;
        }
        if self.idle_grace_ms <= 0 {
            self.close_entry(entry);
            return;
        }
        let shared = Arc::downgrade(self);
        let target = Arc::downgrade(entry);
        let timer = self.options.clock.schedule(
            Duration::from_millis(self.idle_grace_ms as u64),
            Box::new(move || {
                let (Some(shared), Some(entry)) = (shared.upgrade(), target.upgrade()) else {
                    return;
                };
                zc_rt::registry::spawn("mcp-pool-idle-close", move || {
                    let idle = {
                        let mut state = entry.lock();
                        state.close_timer = None;
                        state.refs.is_empty()
                    };
                    if idle {
                        shared.close_entry(&entry);
                    }
                });
            }),
        );
        entry.lock().close_timer = Some(timer);
    }

    /// The settings page's port is a process-wide lease whose connection key is server name,
    /// lease and config only; with an unchanged configuration every list hit the same entry and
    /// returned the first connect result long settled: no reconnect, no probe, no log. A
    /// stopped HTTP/SSE MCP fires no onclose, so the page showed "connected" forever. With an
    /// explicit revalidate the connection is checked first and reconnected in place when dead
    /// (the entry keeps its identity, so other leases of it are not cut to "not leased").
    fn revalidate_entry(
        &self,
        entry: &Arc<PoolEntry>,
        config: &McpServerConfig,
        connect_options: &McpConnectOptions,
        cancel: &CancelToken,
    ) {
        let (slot, mine) = {
            let mut state = entry.lock();
            match &state.revalidating {
                Some(slot) => (slot.clone(), false),
                None => {
                    let slot = Slot::new();
                    state.revalidating = Some(slot.clone());
                    (slot, true)
                }
            }
        };
        if !mine {
            slot.wait();
            return;
        }
        self.run_revalidation(entry, config, connect_options, cancel);
        entry.lock().revalidating = None;
        slot.set(());
    }

    fn run_revalidation(
        &self,
        entry: &Arc<PoolEntry>,
        config: &McpServerConfig,
        connect_options: &McpConnectOptions,
        cancel: &CancelToken,
    ) {
        let connecting = entry.lock().connecting.clone();
        let connected = connecting.wait().is_ok();
        let state = if connected {
            entry
                .adapter
                .status()
                .ok()
                .and_then(|s| s.get(&entry.server_name).map(|s| s.status))
        } else {
            None
        };
        // A handshake in progress (an OAuth authorization pending included) and an explicit
        // disabled / untrusted state are left alone: a reconnect would void the authorization
        // URL already open in the browser and its PKCE/state.
        if matches!(
            state,
            Some(McpServerStatusKind::Connecting)
                | Some(McpServerStatusKind::Disabled)
                | Some(McpServerStatusKind::Untrusted)
        ) {
            return;
        }
        let mut extra = context_map(&entry.connection_context);
        extra.insert("mcpServerName".into(), entry.server_name.clone().into());
        if state == Some(McpServerStatusKind::Connected) {
            let alive = if entry.adapter.implements(McpOptionalMethod::PingServer) {
                entry
                    .adapter
                    .ping_server(&entry.server_name, None)
                    .unwrap_or(false)
            } else {
                true
            };
            if alive {
                extra.insert("status".into(), "completed".into());
                self.log(
                    "debug",
                    "MCP pooled connection revalidated",
                    "mcp.pool.connection.revalidated",
                    extra,
                );
                return;
            }
        }
        extra.insert(
            "mcpConnectionState".into(),
            serde_json::to_value(state)
                .ok()
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| "unknown".into()),
        );
        extra.insert("status".into(), "started".into());
        self.log(
            "warn",
            "MCP pooled connection is stale; reconnecting",
            "mcp.pool.connection.stale",
            extra,
        );
        let slot: Connecting = Slot::new();
        entry.lock().connecting = slot.clone();
        // A failure is expressed by status() and by callers waiting on `connecting`.
        slot.set(
            entry
                .adapter
                .connect_server(&entry.server_name, config, connect_options, cancel),
        );
    }
}

pub fn create_mcp_connection_pool(options: McpConnectionPoolOptions) -> McpConnectionPool {
    let idle_grace_ms = options.idle_grace_ms.unwrap_or(DEFAULT_IDLE_GRACE_MS);
    let logger = options.logger.clone();
    McpConnectionPool {
        shared: Arc::new(PoolShared {
            options,
            idle_grace_ms,
            logger,
            entries: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            lease_sequence: AtomicU64::new(0),
        }),
    }
}

impl McpConnectionPool {
    pub fn acquire_lease(
        &self,
        lease_id: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<Arc<dyn McpPort>, PortError> {
        if self.shared.closed.load(Ordering::SeqCst) {
            return Err(PortError::failed("MCP connection pool is closed"));
        }
        let sequence = self.shared.lease_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let lease_id = format!("{sequence}:{}", lease_id.unwrap_or("lease"));
        let session_id = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Ok(Arc::new(PoolLease {
            pool: self.shared.clone(),
            lease_id,
            session_id,
            state: Arc::new(Mutex::new(LeaseState::default())),
            next_watcher: AtomicU64::new(0),
        }))
    }

    pub fn close(&self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        let pending: Vec<Arc<PoolEntry>> = std::mem::take(&mut *self.shared.entries())
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let shared = self.shared.clone();
        zc_rt::par::par_map(pending, 8, |entry| shared.close_entry(&entry));
    }

    pub fn stats(&self) -> McpConnectionPoolStats {
        let entries = self.shared.entries();
        McpConnectionPoolStats {
            active_connections: entries.len(),
            pending_close_connections: entries
                .iter()
                .filter(|(_, e)| e.lock().refs.is_empty())
                .count(),
        }
    }
}

struct Watcher {
    id: u64,
    listener: Arc<dyn Fn() + Send + Sync>,
    off: Option<McpUnsubscribe>,
}

#[derive(Default)]
struct LeaseState {
    leased: Vec<(String, String)>,
    configured_servers: Vec<(String, McpServerConfig)>,
    app_listeners: Vec<(String, Vec<Watcher>)>,
    lease_closed: bool,
    session_startup_reported: bool,
}

impl LeaseState {
    fn leased_key(&self, server_name: &str) -> Option<String> {
        self.leased
            .iter()
            .find(|(s, _)| s == server_name)
            .map(|(_, k)| k.clone())
    }

    fn set_leased(&mut self, server_name: &str, key: String) {
        match self.leased.iter_mut().find(|(s, _)| s == server_name) {
            Some(slot) => slot.1 = key,
            None => self.leased.push((server_name.to_string(), key)),
        }
    }

    fn take_watchers(&mut self, server_name: &str) -> Vec<Watcher> {
        match self
            .app_listeners
            .iter()
            .position(|(s, _)| s == server_name)
        {
            Some(index) => self.app_listeners.remove(index).1,
            None => Vec::new(),
        }
    }
}

struct PoolLease {
    pool: Arc<PoolShared>,
    lease_id: String,
    session_id: Option<String>,
    state: Arc<Mutex<LeaseState>>,
    next_watcher: AtomicU64,
}

fn config_base(config: &McpServerConfig) -> &McpServerConfigBase {
    match config {
        McpServerConfig::Stdio(c) => &c.base,
        McpServerConfig::Http(c) => &c.base,
        McpServerConfig::Sse(c) => &c.base,
    }
}

fn is_workspace(config: &McpServerConfig) -> bool {
    config_base(config).isolation == Some(McpServerIsolation::Workspace)
}

impl PoolLease {
    fn lock(&self) -> MutexGuard<'_, LeaseState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn invalidate_apps(&self, server_name: &str) {
        let watchers = self.lock().take_watchers(server_name);
        for mut watcher in watchers {
            if let Some(off) = watcher.off.take() {
                off();
            }
            (watcher.listener)();
        }
    }

    fn require_entry(&self, server_name: &str) -> Result<Arc<PoolEntry>, PortError> {
        let key = self.lock().leased_key(server_name);
        key.and_then(|k| self.pool.get(&k)).ok_or_else(|| {
            PortError::failed(format!(
                "MCP server is not leased by this session: {server_name}"
            ))
        })
    }

    fn log_lease(
        &self,
        message: &str,
        event: &str,
        entry: &PoolEntry,
        server_name: &str,
        ref_count: usize,
    ) {
        let mut extra = context_map(&entry.connection_context);
        extra.insert("mcpLeaseId".into(), self.lease_id.clone().into());
        extra.insert("mcpServerName".into(), server_name.into());
        extra.insert("refCount".into(), ref_count.into());
        if let Some(session) = &self.session_id {
            extra.insert("sessionId".into(), session.clone().into());
        }
        self.pool.log("info", message, event, extra);
    }

    /// Drops this lease's ref of `entry`; schedules its close when it was the last.
    fn drop_ref(&self, entry: &Arc<PoolEntry>, server_name: &str) {
        let remaining = {
            let mut state = entry.lock();
            let Some(index) = state.refs.iter().position(|r| r == &self.lease_id) else {
                return;
            };
            state.refs.remove(index);
            state.refs.len()
        };
        if let Some(telemetry) = &self.pool.options.telemetry {
            telemetry.release_owner(&entry.connection_context.mcp_connection_id, &self.lease_id);
        }
        self.log_lease(
            "MCP connection lease released",
            "mcp.pool.lease.released",
            entry,
            server_name,
            remaining,
        );
        if remaining == 0 {
            self.pool.schedule_close(entry);
        }
    }

    fn release(&self, server_name: &str) {
        let key = {
            let mut state = self.lock();
            let Some(key) = state.leased_key(server_name) else {
                return;
            };
            state.leased.retain(|(s, _)| s != server_name);
            key
        };
        self.invalidate_apps(server_name);
        if let Some(entry) = self.pool.get(&key) {
            self.drop_ref(&entry, server_name);
        }
    }

    fn acquire(
        &self,
        server_name: &str,
        config: &McpServerConfig,
        connect_options: &McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<McpServerStatus, PortError> {
        let key = connection_key(config, connect_options, &self.lease_id, server_name);
        let previous_key = self.lock().leased_key(server_name);
        let existing = self.pool.get(&key);
        let (entry, owner_added, connect_now) = match existing {
            Some(entry) => {
                let added = {
                    let mut state = entry.lock();
                    state.close_timer = None;
                    let added = !state.refs.contains(&self.lease_id);
                    if added {
                        state.refs.push(self.lease_id.clone());
                    }
                    added
                };
                if connect_options.revalidate == Some(true) {
                    self.pool
                        .revalidate_entry(&entry, config, connect_options, cancel);
                }
                (entry, added, false)
            }
            None => {
                // Pool, adapter and stdio pid logs had no stable shared key before; a session
                // could not be followed to its MCP child. The context is fixed when the entry
                // is created and every later lease shares the same id.
                let connection_context =
                    create_connection_context(config, connect_options, self.session_id.as_deref());
                if let Some(telemetry) = &self.pool.options.telemetry {
                    telemetry.register_connection(
                        &connection_context.mcp_connection_id,
                        match connection_context.mcp_isolation {
                            McpServerIsolation::Workspace => ZCodeMcpIsolation::Workspace,
                            McpServerIsolation::Session => ZCodeMcpIsolation::Session,
                        },
                        server_name,
                        config_base(config).source.map(|s| {
                            match serde_json::to_value(s.kind)
                                .ok()
                                .and_then(|v| v.as_str().map(str::to_string))
                                .as_deref()
                            {
                                Some("builtin") => ZCodeMcpSource::Builtin,
                                _ => ZCodeMcpSource::Plugin,
                            }
                        }),
                    );
                }
                let adapter = (self.pool.options.create_adapter)(CreateMcpAdapterForPoolInput {
                    connection_context: connection_context.clone(),
                    config: config.clone(),
                    server_name: server_name.to_string(),
                    working_directory: connect_options.working_directory.clone(),
                });
                let entry = Arc::new(PoolEntry {
                    adapter,
                    connection_context: connection_context.clone(),
                    key: key.clone(),
                    server_name: server_name.to_string(),
                    state: Mutex::new(EntryState {
                        close_timer: None,
                        connecting: Slot::new(),
                        refs: vec![self.lease_id.clone()],
                        revalidating: None,
                    }),
                });
                self.pool.entries().push((key.clone(), entry.clone()));
                let mut extra = context_map(&connection_context);
                extra.insert("mcpServerName".into(), server_name.into());
                extra.insert(
                    "transport".into(),
                    match config {
                        McpServerConfig::Stdio(_) => "stdio",
                        McpServerConfig::Http(_) => "http",
                        McpServerConfig::Sse(_) => "sse",
                    }
                    .into(),
                );
                self.pool.log(
                    "info",
                    "MCP pooled connection created",
                    "mcp.pool.connection.created",
                    extra,
                );
                (entry, true, true)
            }
        };
        if connect_now {
            let slot = entry.lock().connecting.clone();
            slot.set(
                entry
                    .adapter
                    .connect_server(server_name, config, connect_options, cancel),
            );
        }
        if let Some(previous_key) = previous_key.as_ref().filter(|k| **k != key) {
            self.invalidate_apps(server_name);
            if let Some(previous) = self.pool.get(previous_key) {
                self.drop_ref(&previous, server_name);
            }
        }
        self.lock().set_leased(server_name, key.clone());
        if owner_added && let Some(telemetry) = &self.pool.options.telemetry {
            telemetry.acquire_owner(
                &entry.connection_context.mcp_connection_id,
                &self.lease_id,
                self.session_id.as_deref(),
            );
        }
        if previous_key.as_deref() != Some(key.as_str()) {
            // A workspace connection is shared by several sessions; the first session cannot
            // be recorded as its only owner. The lease lifecycle is logged on its own to show
            // the many-to-one relation.
            let refs = entry.lock().refs.len();
            self.log_lease(
                "MCP connection lease acquired",
                "mcp.pool.lease.acquired",
                &entry,
                server_name,
                refs,
            );
        }
        let connecting = entry.lock().connecting.clone();
        connecting.wait()
    }

    fn snapshot(&self) -> Result<McpConnectionSnapshot, PortError> {
        let leased = self.lock().leased.clone();
        let mut statuses: JsRecord<McpServerStatus> = JsRecord::new();
        let mut tools = Vec::new();
        for (server_name, key) in &leased {
            let Some(entry) = self.pool.get(key) else {
                continue;
            };
            if let Some(status) = entry.adapter.status()?.get(server_name) {
                statuses.insert(server_name.clone(), status.clone());
            }
            tools.extend(entry.adapter.list_tools()?);
        }
        let report = {
            let mut state = self.lock();
            let report = self.session_id.is_some() && !state.session_startup_reported;
            if report {
                state.session_startup_reported = true;
            }
            report.then(|| state.configured_servers.clone())
        };
        if let (Some(configured), Some(session_id)) = (report, &self.session_id)
            && let Some(telemetry) = &self.pool.options.telemetry
        {
            let enabled: Vec<&(String, McpServerConfig)> = configured
                .iter()
                .filter(|(_, c)| config_base(c).enabled != Some(false))
                .collect();
            let connected = |name: &str| {
                statuses
                    .get(name)
                    .is_some_and(|s| s.status == McpServerStatusKind::Connected)
            };
            let connected_count = enabled.iter().filter(|(n, _)| connected(n)).count() as u64;
            let process_count = enabled
                .iter()
                .filter(|(n, c)| matches!(c, McpServerConfig::Stdio(_)) && connected(n))
                .count() as u64;
            telemetry.record_session_startup(
                enabled.len() as u64,
                connected_count,
                enabled.len() as u64 - connected_count,
                process_count,
                session_id,
            );
        }
        Ok(McpConnectionSnapshot { statuses, tools })
    }

    fn resource_adapter(
        &self,
        server_name: &str,
        method: McpOptionalMethod,
    ) -> Result<Arc<dyn McpPort>, PortError> {
        let adapter = self.require_entry(server_name)?.adapter.clone();
        if !adapter.implements(method) {
            return Err(PortError::failed(format!(
                "MCP adapter does not support resources: {server_name}"
            )));
        }
        Ok(adapter)
    }
}

impl McpPort for PoolLease {
    fn implements(&self, method: McpOptionalMethod) -> bool {
        let _ = method;
        true
    }

    fn on_app_connection_invalidated(
        &self,
        server_name: &str,
        listener: McpAppConnectionListener,
    ) -> Result<McpUnsubscribe, PortError> {
        let entry = self.require_entry(server_name)?;
        let listener: Arc<dyn Fn() + Send + Sync> = Arc::from(listener);
        let forwarded = listener.clone();
        let off = if entry
            .adapter
            .implements(McpOptionalMethod::OnAppConnectionInvalidated)
        {
            Some(
                entry
                    .adapter
                    .on_app_connection_invalidated(server_name, Box::new(move || forwarded()))?,
            )
        } else {
            None
        };
        let id = self.next_watcher.fetch_add(1, Ordering::SeqCst);
        {
            let mut state = self.lock();
            let watcher = Watcher { id, listener, off };
            match state
                .app_listeners
                .iter_mut()
                .find(|(s, _)| s == server_name)
            {
                Some((_, watchers)) => watchers.push(watcher),
                None => state
                    .app_listeners
                    .push((server_name.to_string(), vec![watcher])),
            }
        }
        let state = Arc::downgrade(&self.state);
        let server = server_name.to_string();
        Ok(Box::new(move || {
            let Some(state) = state.upgrade() else { return };
            let watcher = {
                let mut state = state.lock().unwrap_or_else(|p| p.into_inner());
                let Some(index) = state.app_listeners.iter().position(|(s, _)| *s == server) else {
                    return;
                };
                let watchers = &mut state.app_listeners[index].1;
                let found = watchers
                    .iter()
                    .position(|w| w.id == id)
                    .map(|position| watchers.remove(position));
                if watchers.is_empty() {
                    state.app_listeners.remove(index);
                }
                found
            };
            if let Some(off) = watcher.and_then(|mut w| w.off.take()) {
                off();
            }
        }))
    }

    fn app_connection_snapshot(
        &self,
        server_name: &str,
    ) -> Result<Option<McpAppConnection>, PortError> {
        let key = self.lock().leased_key(server_name);
        let Some(entry) = key.and_then(|k| self.pool.get(&k)) else {
            return Ok(None);
        };
        if !entry
            .adapter
            .implements(McpOptionalMethod::AppConnectionSnapshot)
        {
            return Ok(None);
        }
        entry.adapter.app_connection_snapshot(server_name)
    }

    fn wait_for_app_connection(
        &self,
        server_name: &str,
        cancel: &CancelToken,
    ) -> Result<Option<McpAppConnection>, PortError> {
        let key = self.lock().leased_key(server_name);
        let Some(key) = key else { return Ok(None) };
        let Some(entry) = self.pool.get(&key) else {
            return Ok(None);
        };
        let connecting = entry.lock().connecting.clone();
        connecting.wait()?;
        let source = if entry
            .adapter
            .implements(McpOptionalMethod::WaitForAppConnection)
        {
            entry.adapter.wait_for_app_connection(server_name, cancel)?
        } else if entry
            .adapter
            .implements(McpOptionalMethod::AppConnectionSnapshot)
        {
            entry.adapter.app_connection_snapshot(server_name)?
        } else {
            None
        };
        // A shared connection may still be held by other sessions; the end of the wait must
        // not revive this session's lease after it was released or moved.
        let state = self.lock();
        let still = !state.lease_closed
            && state.leased_key(server_name).as_deref() == Some(key.as_str())
            && self.pool.get(&key).is_some_and(|e| Arc::ptr_eq(&e, &entry))
            && Arc::ptr_eq(&entry.lock().connecting, &connecting);
        Ok(if still { source } else { None })
    }

    fn connect_configured_servers(
        &self,
        servers: &[(String, McpServerConfig)],
        options: &McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<McpConnectionSnapshot, PortError> {
        let stale: Vec<String> = {
            let mut state = self.lock();
            state.configured_servers = servers.to_vec();
            state
                .leased
                .iter()
                .map(|(s, _)| s.clone())
                .filter(|s| !servers.iter().any(|(n, _)| n == s))
                .collect()
        };
        for server_name in stale {
            self.release(&server_name);
        }
        let items: Vec<&(String, McpServerConfig)> = servers.iter().collect();
        zc_rt::par::par_try_map(items, servers.len().max(1), |(name, config)| {
            self.acquire(name, config, options, cancel)
        })?;
        self.snapshot()
    }

    fn connect_server(
        &self,
        name: &str,
        config: &McpServerConfig,
        options: &McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<McpServerStatus, PortError> {
        self.acquire(name, config, options, cancel)
    }

    fn disconnect_server(&self, name: &str) -> Result<Option<McpServerStatus>, PortError> {
        let key = self.lock().leased_key(name);
        let status = match key.and_then(|k| self.pool.get(&k)) {
            Some(entry) => entry.adapter.status()?.get(name).cloned(),
            None => None,
        };
        self.release(name);
        Ok(status.map(|status| McpServerStatus {
            status: McpServerStatusKind::Disconnected,
            tool_count: 0,
            updated_at: now_iso(),
            ..status
        }))
    }

    fn ping_server(&self, name: &str, timeout_ms: Option<i64>) -> Result<bool, PortError> {
        let key = self.lock().leased_key(name);
        let Some(entry) = key.and_then(|k| self.pool.get(&k)) else {
            return Ok(false);
        };
        if !entry.adapter.implements(McpOptionalMethod::PingServer) {
            return Ok(true);
        }
        entry.adapter.ping_server(name, timeout_ms)
    }

    fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
        Ok(self.snapshot()?.statuses)
    }

    fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
        Ok(self.snapshot()?.tools)
    }

    fn tool_list_revision(&self) -> Option<i64> {
        let mut keys: Vec<String> = Vec::new();
        for (_, key) in self.lock().leased.iter() {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        Some(
            keys.iter()
                .filter_map(|k| self.pool.get(k))
                .map(|e| e.adapter.tool_list_revision().unwrap_or(0))
                .sum(),
        )
    }

    fn call_tool(
        &self,
        request: &McpCallToolRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, PortError> {
        let adapter = self.require_entry(&request.server_name)?.adapter.clone();
        adapter.call_tool(request, options, cancel)
    }

    fn read_resource(
        &self,
        request: &McpReadResourceRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpReadResourceResult, PortError> {
        self.resource_adapter(&request.server_name, McpOptionalMethod::ReadResource)?
            .read_resource(request, options, cancel)
    }

    // Resource lists and subscriptions go through the adapter of the same entry; the registry
    // lives in the adapter (the connection layer), shared by sessions.
    fn list_resources(
        &self,
        request: &McpListResourcesRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpListResourcesResult, PortError> {
        self.resource_adapter(&request.server_name, McpOptionalMethod::ListResources)?
            .list_resources(request, options, cancel)
    }

    fn list_resource_templates(
        &self,
        request: &McpListResourcesRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<McpListResourceTemplatesResult, PortError> {
        self.resource_adapter(
            &request.server_name,
            McpOptionalMethod::ListResourceTemplates,
        )?
        .list_resource_templates(request, options, cancel)
    }

    fn subscribe_resource(
        &self,
        request: &McpResourceSubscriptionRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        self.resource_adapter(&request.server_name, McpOptionalMethod::SubscribeResource)?
            .subscribe_resource(request, options, cancel)
    }

    fn unsubscribe_resource(
        &self,
        request: &McpResourceSubscriptionRequest,
        options: &McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        let adapter = self.require_entry(&request.server_name)?.adapter.clone();
        if !adapter.implements(McpOptionalMethod::UnsubscribeResource) {
            return Ok(());
        }
        adapter.unsubscribe_resource(request, options, cancel)
    }

    fn unsubscribe_resources_by_subscriber(&self, prefix: &str) -> Result<i64, PortError> {
        let mut released = 0;
        let mut seen: Vec<String> = Vec::new();
        let keys: Vec<String> = self.lock().leased.iter().map(|(_, k)| k.clone()).collect();
        for key in keys {
            if seen.contains(&key) {
                continue;
            }
            seen.push(key.clone());
            if let Some(entry) = self.pool.get(&key)
                && entry
                    .adapter
                    .implements(McpOptionalMethod::UnsubscribeResourcesBySubscriber)
            {
                released += entry.adapter.unsubscribe_resources_by_subscriber(prefix)?;
            }
        }
        Ok(released)
    }

    fn close(&self) -> Result<(), PortError> {
        let names: Vec<String> = {
            let mut state = self.lock();
            if state.lease_closed {
                return Ok(());
            }
            state.lease_closed = true;
            state.leased.iter().map(|(s, _)| s.clone()).collect()
        };
        for name in names {
            self.release(&name);
        }
        Ok(())
    }
}

fn create_connection_context(
    config: &McpServerConfig,
    connect_options: &McpConnectOptions,
    session_id: Option<&str>,
) -> McpConnectionContext {
    let isolation = if is_workspace(config) {
        McpServerIsolation::Workspace
    } else {
        McpServerIsolation::Session
    };
    McpConnectionContext {
        mcp_connection_id: random_uuid(),
        mcp_isolation: isolation,
        session_id: session_id
            .filter(|_| isolation == McpServerIsolation::Session)
            .map(str::to_string),
        workspace_key: resolve_workspace_key(connect_options),
    }
}

fn resolve_workspace_key(connect_options: &McpConnectOptions) -> Option<String> {
    connect_options
        .workspace_identity
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            connect_options
                .working_directory
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string)
}

/// Session isolation by default; only a stateless server that declares `workspace` is reused
/// across sessions.
fn connection_key(
    config: &McpServerConfig,
    connect_options: &McpConnectOptions,
    lease_id: &str,
    server_name: &str,
) -> String {
    let scope = if is_workspace(config) {
        resolve_workspace_key(connect_options).unwrap_or_default()
    } else {
        lease_id.to_string()
    };
    let config_value = serde_json::to_value(config).unwrap_or(Value::Null);
    [
        server_name.to_string(),
        scope,
        stable_stringify(&config_value),
    ]
    .join("\u{0}")
}

/// JSON with object keys sorted (by UTF-16 code units, as `toSorted()`).
fn stable_stringify(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(stable_stringify)
                .collect::<Vec<_>>()
                .join(",")
        ),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        zc_json::stringify::quote(k),
                        stable_stringify(&map[k])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        scalar => zc_json::stringify::to_string(scalar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicI64;

    const PROBE: &str = include_str!("../../../../lanes/t22/pool_probe.out");

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeAdapter {
        id: i64,
        server: String,
        log: Log,
        ping: Arc<AtomicBool>,
    }

    fn push(log: &Log, line: String) {
        log.lock().unwrap_or_else(|p| p.into_inner()).push(line);
    }

    fn status(kind: &str) -> McpServerStatus {
        serde_json::from_value(serde_json::json!({"status": kind, "transport": "stdio", "toolCount": 1, "updatedAt": "T"}))
            .expect("status JSON")
    }

    impl McpPort for FakeAdapter {
        fn implements(&self, method: McpOptionalMethod) -> bool {
            method == McpOptionalMethod::PingServer
        }
        fn connect_configured_servers(
            &self,
            _: &[(String, McpServerConfig)],
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpConnectionSnapshot, PortError> {
            Err(PortError::failed("unused"))
        }
        fn connect_server(
            &self,
            name: &str,
            _: &McpServerConfig,
            _: &McpConnectOptions,
            _: &CancelToken,
        ) -> Result<McpServerStatus, PortError> {
            push(&self.log, format!("connect {} {name}", self.id));
            Ok(status("connected"))
        }
        fn disconnect_server(&self, _: &str) -> Result<Option<McpServerStatus>, PortError> {
            Ok(None)
        }
        fn ping_server(&self, _: &str, _: Option<i64>) -> Result<bool, PortError> {
            push(&self.log, format!("ping {}", self.id));
            Ok(self.ping.load(Ordering::SeqCst))
        }
        fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
            let mut record = JsRecord::new();
            record.insert(self.server.clone(), status("connected"));
            Ok(record)
        }
        fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
            Ok(vec![serde_json::from_value(serde_json::json!({"serverName": self.server, "toolName": format!("t{}", self.id), "name": format!("t{}", self.id), "inputSchema": {"type": "object"}})).expect("tool JSON")])
        }
        fn tool_list_revision(&self) -> Option<i64> {
            Some(self.id * 10)
        }
        fn call_tool(
            &self,
            request: &McpCallToolRequest,
            _: &McpCallToolOptions,
            _: &CancelToken,
        ) -> Result<McpToolCallResult, PortError> {
            Ok(serde_json::from_value(serde_json::json!({"content": [{"type": "text", "text": format!("call {} {}", self.id, request.server_name)}]})).expect("result JSON"))
        }
        fn close(&self) -> Result<(), PortError> {
            push(&self.log, format!("close {}", self.id));
            Ok(())
        }
    }

    fn row(name: &str) -> (Value, Vec<String>) {
        let prefix = format!("pool\t{name}\t");
        let line = PROBE
            .lines()
            .find(|l| l.starts_with(&prefix))
            .expect("probe row");
        let mut fields = line[prefix.len()..].split('\t');
        let value = serde_json::from_str(fields.next().unwrap_or_default()).expect("value JSON");
        let log = serde_json::from_str(fields.next().unwrap_or_default()).expect("log JSON");
        (value, log)
    }

    fn cfg(json: Value) -> McpServerConfig {
        serde_json::from_value(json).expect("config JSON")
    }

    #[test]
    fn pool_matches_probe() {
        let log: Log = Arc::default();
        let ping = Arc::new(AtomicBool::new(true));
        let ids = Arc::new(AtomicI64::new(0));
        let (l, p) = (log.clone(), ping.clone());
        let pool = create_mcp_connection_pool(McpConnectionPoolOptions {
            create_adapter: Arc::new(move |input: CreateMcpAdapterForPoolInput| {
                let id = ids.fetch_add(1, Ordering::SeqCst) + 1;
                let c = &input.connection_context;
                push(
                    &l,
                    format!(
                        "create {id} {} iso={} ws={} sess={} wd={}",
                        input.server_name,
                        if c.mcp_isolation == McpServerIsolation::Workspace {
                            "workspace"
                        } else {
                            "session"
                        },
                        c.workspace_key.as_deref().unwrap_or("-"),
                        c.session_id.as_deref().unwrap_or("-"),
                        input.working_directory.as_deref().unwrap_or("-"),
                    ),
                );
                Arc::new(FakeAdapter {
                    id,
                    server: input.server_name,
                    log: l.clone(),
                    ping: p.clone(),
                }) as Arc<dyn McpPort>
            }),
            idle_grace_ms: Some(0),
            logger: None,
            telemetry: None,
            clock: Arc::new(zc_rt::SystemClock::new()),
        });
        let take = || std::mem::take(&mut *log.lock().unwrap_or_else(|p| p.into_inner()));
        let check = |name: &str, value: Value| {
            let (expected, expected_log) = row(name);
            assert_eq!((value, take()), (expected, expected_log), "{name}");
        };
        let json = |v: &dyn erased::Ser| v.value();
        let cancel = CancelToken::new();
        let a = pool.acquire_lease(Some("A"), Some(" s1 ")).expect("open");
        let b = pool.acquire_lease(None, Some("s2")).expect("open");
        let config = cfg(serde_json::json!({"type": "stdio", "command": "x", "args": ["a"]}));
        let wcfg =
            cfg(serde_json::json!({"type": "stdio", "command": "x", "isolation": "workspace"}));
        let wd = McpConnectOptions {
            working_directory: Some("/w".into()),
            ..McpConnectOptions::default()
        };
        check(
            "a connect",
            json(&a.connect_server("one", &config, &wd, &cancel)),
        );
        check(
            "b connect same config",
            json(&b.connect_server("one", &config, &wd, &cancel)),
        );
        check("stats 1", json(&pool.stats()));
        let ws_options = McpConnectOptions {
            workspace_identity: Some(" id1 ".into()),
            working_directory: Some("/w".into()),
            ..McpConnectOptions::default()
        };
        check(
            "a ws",
            json(&a.connect_server("ws", &wcfg, &ws_options, &cancel)),
        );
        let id1 = McpConnectOptions {
            workspace_identity: Some("id1".into()),
            ..McpConnectOptions::default()
        };
        check("b ws", json(&b.connect_server("ws", &wcfg, &id1, &cancel)));
        check("stats 2", json(&pool.stats()));
        let names: Vec<Value> = a
            .list_tools()
            .expect("tools")
            .iter()
            .map(|t| serde_json::json!({"serverName": t.server_name, "name": t.name}))
            .collect();
        check("a tools", Value::Array(names));
        check("a status", json(&a.status()));
        check("a revision", json(&a.tool_list_revision()));
        let call = |server: &str| -> McpCallToolRequest {
            serde_json::from_value(serde_json::json!({"serverName": server, "toolName": "t"}))
                .expect("request JSON")
        };
        check(
            "a call",
            json(&a.call_tool(&call("one"), &McpCallToolOptions::default(), &cancel)),
        );
        let message = |e: PortError| match e {
            PortError::Failed { message, .. } => message,
            other => other.to_string(),
        };
        let err = a
            .call_tool(&call("zz"), &McpCallToolOptions::default(), &cancel)
            .err()
            .map(message);
        check("a call unleased", json(&err));
        check("a ping", json(&a.ping_server("one", None)));
        check("a ping unleased", json(&a.ping_server("zz", None)));
        ping.store(false, Ordering::SeqCst);
        let revalidate = McpConnectOptions {
            working_directory: Some("/w".into()),
            revalidate: Some(true),
            ..McpConnectOptions::default()
        };
        check(
            "a revalidate dead",
            json(&a.connect_server("one", &config, &revalidate, &cancel)),
        );
        ping.store(true, Ordering::SeqCst);
        check(
            "a revalidate alive",
            json(&a.connect_server("one", &config, &revalidate, &cancel)),
        );
        let changed = cfg(serde_json::json!({"type": "stdio", "command": "x", "args": ["b"]}));
        check(
            "a config change",
            json(&a.connect_server("one", &changed, &McpConnectOptions::default(), &cancel)),
        );
        check("stats 3", json(&pool.stats()));
        let mut disconnected = json(&a.disconnect_server("one"));
        let updated = disconnected["updatedAt"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(zc_json::date::parse_iso(&updated).is_some(), "{updated}");
        disconnected["updatedAt"] = "NOW".into();
        check("a disconnect", disconnected);
        check("a disconnect again", json(&a.disconnect_server("one")));
        let servers = vec![
            ("ws".to_string(), wcfg.clone()),
            (
                "two".to_string(),
                cfg(serde_json::json!({"type": "stdio", "command": "y", "enabled": false})),
            ),
        ];
        let snapshot = a
            .connect_configured_servers(&servers, &id1, &cancel)
            .expect("connected");
        let tools: Vec<Value> = snapshot
            .tools
            .iter()
            .map(|t| serde_json::json!({"serverName": t.server_name, "name": t.name}))
            .collect();
        check(
            "a configured",
            serde_json::json!({"statuses": snapshot.statuses, "tools": tools}),
        );
        check("stats 4", json(&pool.stats()));
        a.close().expect("closed");
        check("a closed", json(&pool.stats()));
        b.close().expect("closed");
        check("b closed", json(&pool.stats()));
        pool.close();
        let closed = pool.acquire_lease(None, None).err().map(message);
        check("closed pool", json(&closed));
    }

    /// Serializes the `Ok` side of a result (or a plain value) for the probe comparison.
    mod erased {
        use serde::Serialize;
        use serde_json::Value;
        use zc_contracts::interfaces::session_port::PortError;

        pub(super) trait Ser {
            fn value(&self) -> Value;
        }

        impl<T: Serialize> Ser for Result<T, PortError> {
            fn value(&self) -> Value {
                match self {
                    Ok(v) => serde_json::to_value(v).expect("serializes"),
                    Err(e) => panic!("unexpected error {e:?}"),
                }
            }
        }

        macro_rules! plain {
            ($($t:ty),*) => {$(impl Ser for $t {
                fn value(&self) -> Value { serde_json::to_value(self).expect("serializes") }
            })*};
        }
        plain!(super::McpConnectionPoolStats, Option<i64>, Option<String>);
    }
}
