//! Port of `apps/zcode-cli/packages/adapters/src/mcp/telemetry.ts` (331 lines): the tracker of
//! MCP server processes (start, crash, session startup, memory events, the process listing of
//! the resource manager).
//!
//! Nothing here leaves the machine: events go to the caller's `on_event` (the original sends
//! them to its host over local IPC), and the ids are salted HMACs.
//!
//! Differences:
//! - JavaScript object identity (`connections.get(id) === connection && connection.process ===
//!   trackedProcess`) is a registration serial plus the instance id of the process.
//! - `onEvent` that throws is swallowed in the original; here a panic of `on_event` is caught.
//!   Events are emitted after the tracker's lock is released.
//! - `now` is the wall time of the given clock; `randomId` defaults to a random UUID.

use std::sync::{Arc, Mutex};

use ring::hmac;
use serde::Serialize;
use zc_contracts::events::session_events::random_uuid;
use zc_rt::Clock;
use zc_shared::zcode_protocol::index::{
    ZCodeMcpIsolation, ZCodeMcpMemoryScope, ZCodeMcpSource, ZCodeMcpTelemetryArch,
    ZCodeMcpTelemetryEvent, ZCodeMcpTelemetryMemory, ZCodeMcpTelemetryMemoryKind,
    ZCodeMcpTelemetryPlatform, ZCodeMcpTelemetryProcessCrash, ZCodeMcpTelemetryProcessCrashKind,
    ZCodeMcpTelemetryProcessStart, ZCodeMcpTelemetryProcessStartKind,
    ZCodeMcpTelemetrySessionStartup, ZCodeMcpTelemetrySessionStartupKind,
};

use super::resource_telemetry::{
    McpResourceProcess, McpResourceSamplesHandler, McpResourceTelemetry,
    McpResourceTelemetryOptions, McpResourceTimer, create_mcp_resource_telemetry,
};
use crate::device::process_probe::{ProcessProbe, ProcessTreeScope};

const BUILTIN_MCP_ID_PREFIX: &str = "builtin:";
const BUILTIN_NODE_REPL_SERVER_NAME: &str = "node_repl";
const PLUGIN_MCP_NAMESPACE_PREFIX: &str = "plugin:";

pub type McpTelemetryEvent = ZCodeMcpTelemetryEvent;
pub type McpTelemetrySource = ZCodeMcpSource;
pub type McpTelemetryIsolation = ZCodeMcpIsolation;

/// The ids of a started process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProcessTelemetryIdentity {
    pub mcp_id: String,
    pub mcp_instance_id: String,
}

/// The view of an MCP child process for the resource manager: pid and ownership only, no
/// sample values. The plain serverName / pluginName stay: they travel only between the local
/// host and the CLI, never off the machine; the host uses them to attribute pids of the `ps`
/// tree to plugins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTrackedProcess {
    pub pid: i64,
    pub server_name: String,
    pub mcp_source: McpTelemetrySource,
    /// The plugin name of the `plugin:<name>:<key>` namespace; a builtin host MCP (node_repl)
    /// is completed by the caller from the official plugin table.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
}

/// The consumer of tracker events.
pub type McpTelemetryEventHandler = Arc<dyn Fn(McpTelemetryEvent) + Send + Sync>;

/// The options of [`create_mcp_telemetry_tracker`].
pub struct CreateMcpTelemetryTrackerOptions {
    pub arch: Option<ZCodeMcpTelemetryArch>,
    pub id_salt: String,
    pub clock: Arc<dyn Clock>,
    pub on_event: McpTelemetryEventHandler,
    pub platform: Option<ZCodeMcpTelemetryPlatform>,
    pub random_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub on_resource_samples: Option<McpResourceSamplesHandler>,
    pub process_probe: Option<ProcessProbe>,
    pub logical_cpu_count: Option<u64>,
    pub total_memory_gb: Option<u64>,
    pub timer: Option<Arc<dyn McpResourceTimer>>,
}

#[derive(Debug, Clone)]
struct TrackedProcess {
    instance_id: String,
    pid: i64,
    started_at: u64,
}

#[derive(Debug, Clone)]
struct TrackedConnection {
    serial: u64,
    connection_id: String,
    isolation: McpTelemetryIsolation,
    mcp_id: String,
    mcp_source: McpTelemetrySource,
    server_name: String,
    /// ownerId to sessionId, in insertion order.
    owners: Vec<(String, Option<String>)>,
    process: Option<TrackedProcess>,
    unowned_at: Option<u64>,
}

impl TrackedConnection {
    fn session_count(&self) -> u64 {
        let mut ids: Vec<&String> = Vec::new();
        for (_, session) in &self.owners {
            if let Some(session) = session
                && !ids.contains(&session)
            {
                ids.push(session);
            }
        }
        ids.len() as u64
    }
}

#[derive(Default)]
struct State {
    next_serial: u64,
    connections: Vec<TrackedConnection>,
}

impl State {
    fn get(&mut self, connection_id: &str) -> Option<&mut TrackedConnection> {
        self.connections
            .iter_mut()
            .find(|c| c.connection_id == connection_id)
    }

    fn delete(&mut self, connection_id: &str) {
        self.connections
            .retain(|c| c.connection_id != connection_id);
    }
}

struct Shared {
    arch: ZCodeMcpTelemetryArch,
    platform: ZCodeMcpTelemetryPlatform,
    clock: Arc<dyn Clock>,
    random_id: Arc<dyn Fn() -> String + Send + Sync>,
    on_event: McpTelemetryEventHandler,
    id_salt: String,
    state: Mutex<State>,
}

impl Shared {
    fn now(&self) -> u64 {
        self.clock.wall_ms().max(0) as u64
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Telemetry is a side path: a failing consumer or a closed IPC must not change MCP
    /// connections, reclamation or crash handling.
    fn emit(&self, event: McpTelemetryEvent) {
        let on_event = self.on_event.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_event(event)));
    }
}

/// The MCP telemetry tracker.
#[derive(Clone)]
pub struct McpTelemetryTracker {
    shared: Arc<Shared>,
    resources: McpResourceTelemetry,
}

/// `process.arch` of this process.
fn node_arch() -> ZCodeMcpTelemetryArch {
    let name = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        "powerpc64" => "ppc64",
        "loongarch64" => "loong64",
        other => other,
    };
    ZCodeMcpTelemetryArch::ALL
        .iter()
        .copied()
        .find(|arch| arch.as_str() == name)
        .unwrap_or(ZCodeMcpTelemetryArch::X64)
}

/// `process.platform` of this process.
fn node_platform() -> ZCodeMcpTelemetryPlatform {
    let name = crate::network::subprocess_env::node_platform();
    ZCodeMcpTelemetryPlatform::ALL
        .iter()
        .copied()
        .find(|platform| platform.as_str() == name)
        .unwrap_or(ZCodeMcpTelemetryPlatform::Linux)
}

pub fn create_mcp_telemetry_tracker(
    options: CreateMcpTelemetryTrackerOptions,
) -> McpTelemetryTracker {
    let arch = options.arch.unwrap_or_else(node_arch);
    let platform = options.platform.unwrap_or_else(node_platform);
    let shared = Arc::new(Shared {
        arch,
        platform,
        clock: options.clock.clone(),
        random_id: options
            .random_id
            .clone()
            .unwrap_or_else(|| Arc::new(random_uuid)),
        on_event: options.on_event.clone(),
        id_salt: options.id_salt.clone(),
        state: Mutex::new(State::default()),
    });
    let weak = Arc::downgrade(&shared);
    let resources = create_mcp_resource_telemetry(McpResourceTelemetryOptions {
        arch,
        platform,
        clock: options.clock,
        get_processes: Box::new(move || match weak.upgrade() {
            Some(shared) => resource_processes(&shared),
            None => Vec::new(),
        }),
        on_resource_samples: options.on_resource_samples,
        process_probe: options.process_probe,
        logical_cpu_count: options.logical_cpu_count,
        total_memory_gb: options.total_memory_gb,
        timer: options.timer,
    });
    McpTelemetryTracker { shared, resources }
}

fn resource_processes(shared: &Arc<Shared>) -> Vec<McpResourceProcess> {
    let state = shared.lock();
    state
        .connections
        .iter()
        .filter_map(|connection| {
            let process = connection.process.clone()?;
            let serial = connection.serial;
            let connection_id = connection.connection_id.clone();
            let instance_id = process.instance_id.clone();
            let current = Arc::downgrade(shared);
            let observer = Arc::downgrade(shared);
            let observed_id = connection_id.clone();
            let observed_instance = instance_id.clone();
            Some(McpResourceProcess {
                instance_id: process.instance_id.clone(),
                mcp_id: connection.mcp_id.clone(),
                pid: process.pid,
                started_at: process.started_at,
                is_current: Box::new(move || {
                    current.upgrade().is_some_and(|shared| {
                        shared.lock().connections.iter().any(|c| {
                            c.connection_id == connection_id
                                && c.serial == serial
                                && c.process.as_ref().map(|p| &p.instance_id) == Some(&instance_id)
                        })
                    })
                }),
                observed: Box::new(move |samples, sampled_at, scope| {
                    let Some(shared) = observer.upgrade() else {
                        return;
                    };
                    let event = {
                        let mut state = shared.lock();
                        let Some(connection) = state.get(&observed_id) else {
                            return;
                        };
                        if connection.serial != serial {
                            return;
                        }
                        let Some(samples) = samples else {
                            if connection.owners.is_empty() {
                                connection.process = None;
                                state.delete(&observed_id);
                            }
                            return;
                        };
                        let unowned_ms = match connection.unowned_at {
                            Some(at) if connection.owners.is_empty() => {
                                sampled_at.saturating_sub(at)
                            }
                            _ => 0,
                        };
                        // The tracker's own orphan measure stays; bootstrap no longer sends the
                        // old memory facts over the protocol.
                        ZCodeMcpTelemetryEvent::Memory(ZCodeMcpTelemetryMemory {
                            arch: shared.arch,
                            occurred_at: sampled_at,
                            platform: shared.platform,
                            kind: ZCodeMcpTelemetryMemoryKind::Memory,
                            mcp_id: connection.mcp_id.clone(),
                            mcp_instance_id: observed_instance.clone(),
                            mcp_isolation: connection.isolation,
                            mcp_source: connection.mcp_source,
                            memory_kb: samples.iter().map(|s| s.rss_kb as f64).sum(),
                            memory_scope: match scope {
                                ProcessTreeScope::ProcessTree => ZCodeMcpMemoryScope::ProcessTree,
                                ProcessTreeScope::DirectProcess => {
                                    ZCodeMcpMemoryScope::DirectProcess
                                }
                            },
                            orphan_suspected: connection.owners.is_empty() && unowned_ms > 60_000,
                            owner_session_count: connection.session_count(),
                            unowned_seconds: unowned_ms as f64 / 1_000.0,
                        })
                    };
                    shared.emit(event);
                }),
            })
        })
        .collect()
}

impl McpTelemetryTracker {
    pub fn acquire_owner(&self, connection_id: &str, owner_id: &str, session_id: Option<&str>) {
        let mut state = self.shared.lock();
        let Some(connection) = state.get(connection_id) else {
            return;
        };
        let session = session_id.map(str::to_string);
        match connection.owners.iter_mut().find(|(id, _)| id == owner_id) {
            Some(entry) => entry.1 = session,
            None => connection.owners.push((owner_id.to_string(), session)),
        }
        connection.unowned_at = None;
    }

    pub fn record_process_crashed(
        &self,
        connection_id: &str,
        exit_code: Option<i64>,
        signal: Option<&str>,
    ) {
        let event = {
            let mut state = self.shared.lock();
            let Some(connection) = state.get(connection_id) else {
                return;
            };
            let Some(process) = connection.process.take() else {
                return;
            };
            let occurred_at = self.shared.now();
            ZCodeMcpTelemetryEvent::ProcessCrash(ZCodeMcpTelemetryProcessCrash {
                arch: self.shared.arch,
                occurred_at,
                platform: self.shared.platform,
                kind: ZCodeMcpTelemetryProcessCrashKind::ProcessCrash,
                mcp_id: connection.mcp_id.clone(),
                mcp_instance_id: process.instance_id,
                mcp_isolation: connection.isolation,
                mcp_source: connection.mcp_source,
                affected_session_count: connection.session_count(),
                exit_code,
                signal: signal.map(str::to_string),
                uptime_ms: occurred_at.saturating_sub(process.started_at) as f64,
            })
        };
        self.shared.emit(event);
    }

    pub fn record_process_closed(&self, connection_id: &str) {
        let mut state = self.shared.lock();
        let Some(connection) = state.get(connection_id) else {
            return;
        };
        connection.process = None;
        if connection.owners.is_empty() {
            state.delete(connection_id);
        }
    }

    pub fn record_process_started(
        &self,
        connection_id: &str,
        pid: i64,
    ) -> Option<McpProcessTelemetryIdentity> {
        if pid <= 0 {
            return None;
        }
        let (identity, event) = {
            let mut state = self.shared.lock();
            let connection = state.get(connection_id)?;
            let mcp_instance_id = (self.shared.random_id)();
            let occurred_at = self.shared.now();
            connection.process = Some(TrackedProcess {
                instance_id: mcp_instance_id.clone(),
                pid,
                started_at: occurred_at,
            });
            if connection.owners.is_empty() && connection.unowned_at.is_none() {
                connection.unowned_at = Some(occurred_at);
            }
            let event = ZCodeMcpTelemetryEvent::ProcessStart(ZCodeMcpTelemetryProcessStart {
                arch: self.shared.arch,
                occurred_at,
                platform: self.shared.platform,
                kind: ZCodeMcpTelemetryProcessStartKind::ProcessStart,
                mcp_id: connection.mcp_id.clone(),
                mcp_instance_id: mcp_instance_id.clone(),
                mcp_isolation: connection.isolation,
                mcp_source: connection.mcp_source,
            });
            let identity = McpProcessTelemetryIdentity {
                mcp_id: connection.mcp_id.clone(),
                mcp_instance_id,
            };
            (identity, event)
        };
        self.shared.emit(event);
        Some(identity)
    }

    pub fn record_session_startup(
        &self,
        configured_count: u64,
        connected_count: u64,
        failed_count: u64,
        process_count: u64,
        session_id: &str,
    ) {
        self.shared.emit(ZCodeMcpTelemetryEvent::SessionStartup(
            ZCodeMcpTelemetrySessionStartup {
                arch: self.shared.arch,
                occurred_at: self.shared.now(),
                platform: self.shared.platform,
                kind: ZCodeMcpTelemetrySessionStartupKind::SessionStartup,
                configured_count,
                connected_count,
                failed_count,
                process_count,
                session_id: session_id.to_string(),
            },
        ));
    }

    pub fn release_owner(&self, connection_id: &str, owner_id: &str) {
        let now = self.shared.now();
        let mut state = self.shared.lock();
        let Some(connection) = state.get(connection_id) else {
            return;
        };
        let Some(index) = connection.owners.iter().position(|(id, _)| id == owner_id) else {
            return;
        };
        connection.owners.remove(index);
        if !connection.owners.is_empty() {
            return;
        }
        connection.unowned_at = Some(now);
        // After a process crash the pool entry still lives through the idle grace when the
        // last owner leaves. Deleting the registration here would make a new process of the
        // same reused workspace entry lose its telemetry for good. The pool's closeEntry ends
        // a registration explicitly with unregister; releasing an owner only records the time.
    }

    pub fn register_connection(
        &self,
        connection_id: &str,
        isolation: McpTelemetryIsolation,
        server_name: &str,
        source: Option<McpTelemetrySource>,
    ) {
        let mcp_source = source.unwrap_or_else(|| resolve_mcp_source(server_name));
        let mcp_id = resolve_mcp_id(server_name, mcp_source, &self.shared.id_salt);
        let mut state = self.shared.lock();
        state.next_serial += 1;
        let connection = TrackedConnection {
            serial: state.next_serial,
            connection_id: connection_id.to_string(),
            isolation,
            mcp_id,
            mcp_source,
            server_name: server_name.to_string(),
            owners: Vec::new(),
            process: None,
            unowned_at: None,
        };
        match state
            .connections
            .iter_mut()
            .find(|c| c.connection_id == connection_id)
        {
            Some(slot) => *slot = connection,
            None => state.connections.push(connection),
        }
    }

    pub fn unregister_connection(&self, connection_id: &str) {
        let now = self.shared.now();
        let mut state = self.shared.lock();
        let Some(connection) = state.get(connection_id) else {
            return;
        };
        // The pool entry reached its end; a leftover lease no longer counts as owner. When the
        // process tree could not be reclaimed the process stays for later samples to mark it
        // orphaned; the registration is deleted once the process closed or the OS no longer
        // sees it.
        connection.owners.clear();
        if connection.unowned_at.is_none() {
            connection.unowned_at = Some(now);
        }
        if connection.process.is_none() {
            state.delete(connection_id);
        }
    }

    /// The MCP connections that still have a live process record (memory only, no I/O).
    pub fn list_processes(&self) -> Vec<McpTrackedProcess> {
        let state = self.shared.lock();
        state
            .connections
            .iter()
            .filter_map(|connection| {
                let process = connection.process.as_ref()?;
                Some(McpTrackedProcess {
                    pid: process.pid,
                    server_name: connection.server_name.clone(),
                    mcp_source: connection.mcp_source,
                    plugin_name: resolve_plugin_name(&connection.server_name),
                })
            })
            .collect()
    }

    pub fn sample_now(&self) {
        self.resources.sample_now();
    }

    pub fn start(&self) {
        self.resources.start();
    }

    pub fn stop(&self) {
        self.resources.stop();
    }
}

/// `plugin:<name>:<key>` to `<name>`; `None` outside the plugin namespace.
pub fn resolve_plugin_name(server_name: &str) -> Option<String> {
    let rest = server_name.strip_prefix(PLUGIN_MCP_NAMESPACE_PREFIX)?;
    let name = rest.split(':').next().unwrap_or_default().trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn resolve_mcp_source(server_name: &str) -> McpTelemetrySource {
    if server_name == BUILTIN_NODE_REPL_SERVER_NAME {
        return ZCodeMcpSource::Builtin;
    }
    if server_name.starts_with(PLUGIN_MCP_NAMESPACE_PREFIX) {
        ZCodeMcpSource::Plugin
    } else {
        ZCodeMcpSource::Custom
    }
}

fn resolve_mcp_id(server_name: &str, source: McpTelemetrySource, id_salt: &str) -> String {
    if source == ZCodeMcpSource::Builtin {
        let public_name = server_name
            .strip_prefix(PLUGIN_MCP_NAMESPACE_PREFIX)
            .unwrap_or(server_name);
        let encoded: Vec<String> = public_name.split(':').map(encode_mcp_id_segment).collect();
        return format!("{BUILTIN_MCP_ID_PREFIX}{}", encoded.join(":"));
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, id_salt.as_bytes());
    let tag = hmac::sign(&key, server_name.as_bytes());
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("{}:{}", source.as_str(), &hex[..12])
}

/// `encodeURIComponent` throws on a lone surrogate, and telemetry encoding must never block an
/// MCP start; every UTF-8 byte outside `[A-Za-z0-9._~-]` becomes a stable `%HH`.
fn encode_mcp_id_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use zc_rt::FakeClock;

    const PROBE: &str = include_str!("../../../../lanes/t22/telemetry_probe.out");

    fn rows(prefix: &str) -> Vec<&'static str> {
        PROBE
            .lines()
            .filter(|line| line.starts_with(prefix))
            .map(|line| line.rsplit('\t').next().unwrap_or_default())
            .collect()
    }

    fn row(prefix: &str) -> &'static str {
        rows(prefix)[0]
    }

    fn same(got: &impl Serialize, expected: &str) {
        let got = serde_json::to_value(got).expect("plain data serializes");
        let expected: serde_json::Value =
            serde_json::from_str(expected).expect("probe row is JSON");
        assert_eq!(got, expected);
    }

    #[test]
    fn tracker_matches_probe() {
        let clock = Arc::new(FakeClock::new(1000));
        let ids = Arc::new(AtomicU64::new(0));
        let events: Arc<Mutex<Vec<McpTelemetryEvent>>> = Arc::default();
        let sink = events.clone();
        let t = create_mcp_telemetry_tracker(CreateMcpTelemetryTrackerOptions {
            arch: Some(ZCodeMcpTelemetryArch::X64),
            id_salt: "salt-1".into(),
            clock: clock.clone(),
            on_event: Arc::new(move |e| sink.lock().unwrap_or_else(|p| p.into_inner()).push(e)),
            platform: Some(ZCodeMcpTelemetryPlatform::Linux),
            random_id: Some(Arc::new(move || {
                format!("inst-{}", ids.fetch_add(1, Ordering::SeqCst) + 1)
            })),
            on_resource_samples: None,
            process_probe: None,
            logical_cpu_count: Some(4),
            total_memory_gb: Some(16),
            timer: None,
        });
        let names = [
            "custom-a",
            "plugin:acme:srv",
            "node_repl",
            "plugin:node_repl:x y",
            "plugin: :k",
            "plugin:",
        ];
        for (i, n) in names.iter().enumerate() {
            t.register_connection(&format!("c{i}"), ZCodeMcpIsolation::Workspace, n, None);
        }
        t.register_connection(
            "b1",
            ZCodeMcpIsolation::Session,
            "plugin:z/\u{e9}:k",
            Some(ZCodeMcpSource::Builtin),
        );
        let started = rows("started\t");
        for (i, _) in names.iter().enumerate() {
            same(
                &t.record_process_started(&format!("c{i}"), 100 + i as i64),
                started[i],
            );
        }
        same(&t.record_process_started("b1", 200), row("started\tb1\t"));
        same(
            &t.record_process_started("c0", 0),
            row("started\tbad pid\t"),
        );
        same(
            &t.record_process_started("zz", 5),
            row("started\tunknown\t"),
        );
        t.acquire_owner("c0", "o1", Some("s1"));
        t.acquire_owner("c0", "o2", Some("s1"));
        t.acquire_owner("c0", "o3", None);
        clock.advance(std::time::Duration::from_millis(60_000));
        t.record_process_crashed("c0", Some(1), None);
        t.record_process_crashed("c0", Some(1), None);
        t.record_session_startup(3, 2, 1, 2, "s1");
        t.record_process_closed("c1");
        t.unregister_connection("c2");
        t.release_owner("c0", "o1");
        same(&t.list_processes(), row("list\tafter\t"));
        let plugin: Vec<Option<String>> =
            ["plugin:a:b", "plugin: x :b", "plugin:", "x", "plugin:a"]
                .iter()
                .map(|n| resolve_plugin_name(n))
                .collect();
        same(&plugin, row("plugin\tnames\t"));
        let got = events.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let expected = rows("event\t");
        assert_eq!(got.len(), expected.len());
        for (event, expected) in got.iter().zip(expected) {
            same(event, expected);
        }
    }
}
