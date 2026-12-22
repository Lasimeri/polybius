//! Port of `apps/zcode-cli/packages/adapters/src/mcp/resource-telemetry.ts` (166 lines): the
//! periodic resource samples (RSS, CPU time) of the MCP server process trees.
//!
//! Nothing here leaves the machine: the samples go to the caller's `on_resource_samples`.
//!
//! Differences:
//! - `sampleNow` is a blocking function (the probe reads `/proc` or runs `ps`); the in-flight
//!   flag is atomic, and the state is locked only between the probe calls, never across them.
//! - The default timer is a thread of `zc_rt::registry` that sleeps on the given clock between
//!   samples (`setInterval` with `unref`); [`McpResourceTimer`] keeps the original's seam.
//! - `cpus().length` is `std::thread::available_parallelism`; `totalmem()` is `MemTotal` of
//!   `/proc/meminfo` (0 when it cannot be read).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zc_contracts::events::session_events::random_uuid;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_shared::zcode_protocol::index::{
    ZCODE_MCP_RESOURCE_SAMPLE_INTERVAL_MS, ZCodeMcpResourceSample, ZCodeMcpTelemetryArch,
    ZCodeMcpTelemetryPlatform,
};

use crate::device::process_probe::{
    CreateProcessProbeOptions, ProcessProbe, ProcessProbeSample, ProcessTreeScope,
    create_process_probe,
};

/// A running interval of a [`McpResourceTimer`].
pub type McpResourceTimerHandle = Box<dyn std::any::Any + Send>;

/// The callback of an interval.
pub type McpResourceTimerCallback = Arc<dyn Fn() + Send + Sync>;

/// `setInterval` / `clearInterval` (the seam of the original's `timer` option).
pub trait McpResourceTimer: Send + Sync {
    fn set_interval(
        &self,
        callback: McpResourceTimerCallback,
        interval_ms: u64,
    ) -> Result<McpResourceTimerHandle, String>;
    fn clear_interval(&self, handle: McpResourceTimerHandle) -> Result<(), String>;
}

/// The default timer: one registry thread per interval, sleeping on the clock.
pub struct ClockIntervalTimer {
    clock: Arc<dyn Clock>,
}

impl ClockIntervalTimer {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        ClockIntervalTimer { clock }
    }
}

impl McpResourceTimer for ClockIntervalTimer {
    fn set_interval(
        &self,
        callback: McpResourceTimerCallback,
        interval_ms: u64,
    ) -> Result<McpResourceTimerHandle, String> {
        let cancel = CancelToken::new();
        let thread_cancel = cancel.clone();
        let clock = self.clock.clone();
        zc_rt::registry::Registry::global()
            .try_spawn("mcp-resource-telemetry", move || {
                while clock
                    .sleep(Duration::from_millis(interval_ms), &thread_cancel)
                    .is_ok()
                {
                    callback();
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Box::new(cancel))
    }

    fn clear_interval(&self, handle: McpResourceTimerHandle) -> Result<(), String> {
        let cancel = handle
            .downcast::<CancelToken>()
            .map_err(|_| "not a handle of this timer".to_string())?;
        cancel.cancel(CancelReason::Shutdown);
        Ok(())
    }
}

/// `observed(samples, sampledAt, scope)`.
pub type McpResourceObserved =
    Box<dyn Fn(Option<&[ProcessProbeSample]>, u64, ProcessTreeScope) + Send + Sync>;

/// One tracked MCP process.
pub struct McpResourceProcess {
    pub instance_id: String,
    pub mcp_id: String,
    pub pid: i64,
    pub started_at: u64,
    /// An old instance restarted or unregistered while the probe ran contributes nothing and
    /// does not change the tracker.
    pub is_current: Box<dyn Fn() -> bool + Send + Sync>,
    pub observed: McpResourceObserved,
}

/// The consumer of a batch of samples.
pub type McpResourceSamplesHandler = Arc<dyn Fn(Vec<ZCodeMcpResourceSample>) + Send + Sync>;

/// The options of [`create_mcp_resource_telemetry`].
pub struct McpResourceTelemetryOptions {
    pub arch: ZCodeMcpTelemetryArch,
    pub platform: ZCodeMcpTelemetryPlatform,
    pub clock: Arc<dyn Clock>,
    pub get_processes: Box<dyn Fn() -> Vec<McpResourceProcess> + Send + Sync>,
    pub on_resource_samples: Option<McpResourceSamplesHandler>,
    pub process_probe: Option<ProcessProbe>,
    pub logical_cpu_count: Option<u64>,
    pub total_memory_gb: Option<u64>,
    pub timer: Option<Arc<dyn McpResourceTimer>>,
}

struct Baselines {
    previous_at: Option<u64>,
    previous: HashMap<String, HashMap<i64, i64>>,
}

struct Inner {
    options: McpResourceTelemetryOptions,
    probe: ProcessProbe,
    logical_cpu_count: u64,
    total_memory_gb: u64,
    instance_token: String,
    timer: Arc<dyn McpResourceTimer>,
    handle: Mutex<Option<McpResourceTimerHandle>>,
    generation: AtomicU64,
    in_flight: AtomicBool,
    baselines: Mutex<Baselines>,
}

/// One timer and one probe per tracker; a CPU baseline lives only until the next sample, no
/// history is kept.
#[derive(Clone)]
pub struct McpResourceTelemetry {
    inner: Arc<Inner>,
}

fn relock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// `os.totalmem()` in bytes.
fn total_memory_bytes() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("MemTotal:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|kb| kb.parse::<u64>().ok())
        })
        .map(|kb| kb * 1024)
        .unwrap_or(0)
}

pub fn create_mcp_resource_telemetry(
    mut options: McpResourceTelemetryOptions,
) -> McpResourceTelemetry {
    let probe = options.process_probe.take().unwrap_or_else(|| {
        create_process_probe(CreateProcessProbeOptions {
            platform: Some(options.platform.as_str().to_string()),
            ..CreateProcessProbeOptions::default()
        })
    });
    let logical_cpu_count = options.logical_cpu_count.unwrap_or_else(|| {
        std::thread::available_parallelism()
            .map(|n| n.get() as u64)
            .unwrap_or(1)
            .max(1)
    });
    let total_memory_gb = options
        .total_memory_gb
        .unwrap_or_else(|| (total_memory_bytes() as f64 / 1024f64.powi(3)).round() as u64);
    let timer = options
        .timer
        .clone()
        .unwrap_or_else(|| Arc::new(ClockIntervalTimer::new(options.clock.clone())));
    McpResourceTelemetry {
        inner: Arc::new(Inner {
            options,
            probe,
            logical_cpu_count,
            total_memory_gb,
            instance_token: random_uuid(),
            timer,
            handle: Mutex::new(None),
            generation: AtomicU64::new(0),
            in_flight: AtomicBool::new(false),
            baselines: Mutex::new(Baselines {
                previous_at: None,
                previous: HashMap::new(),
            }),
        }),
    }
}

impl McpResourceTelemetry {
    /// Takes one sample now (a second call while one runs returns at once).
    pub fn sample_now(&self) {
        let inner = &self.inner;
        if inner.in_flight.load(Ordering::SeqCst) {
            return;
        }
        let processes = (inner.options.get_processes)();
        if processes.is_empty() {
            let mut baselines = relock(&inner.baselines);
            baselines.previous.clear();
            baselines.previous_at = None;
            return;
        }
        if inner.in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let sample_generation = inner.generation.load(Ordering::SeqCst);
        let sampled_at = inner.options.clock.wall_ms().max(0) as u64;
        self.sample(&processes, sample_generation, sampled_at);
        inner.in_flight.store(false, Ordering::SeqCst);
    }

    fn sample(&self, processes: &[McpResourceProcess], sample_generation: u64, sampled_at: u64) {
        let inner = &self.inner;
        inner.probe.reset();
        let pids: Vec<i64> = processes.iter().map(|entry| entry.pid).collect();
        let trees = inner.probe.sample_process_trees(&pids);
        if sample_generation != inner.generation.load(Ordering::SeqCst) {
            return;
        }
        let Some(trees) = trees else {
            let mut baselines = relock(&inner.baselines);
            baselines.previous.clear();
            baselines.previous_at = None;
            return;
        };
        let (previous_at, previous) = {
            let mut baselines = relock(&inner.baselines);
            (
                baselines.previous_at,
                std::mem::take(&mut baselines.previous),
            )
        };
        let interval_ms = match previous_at {
            None => ZCODE_MCP_RESOURCE_SAMPLE_INTERVAL_MS as f64,
            Some(at) => (sampled_at.saturating_sub(at)).max(1) as f64,
        };
        let mut next: HashMap<String, HashMap<i64, i64>> = HashMap::new();
        let mut groups: Vec<ZCodeMcpResourceSample> = Vec::new();
        let mut seen_pids: HashSet<i64> = HashSet::new();
        for entry in processes {
            if !(entry.is_current)() {
                continue;
            }
            let tree = trees
                .iter()
                .find(|(pid, _)| *pid == entry.pid)
                .map(|(_, samples)| samples.as_slice());
            (entry.observed)(tree, sampled_at, inner.probe.tree_scope);
            let Some(tree) = tree.filter(|tree| !tree.is_empty()) else {
                continue;
            };
            let existing = groups.iter().position(|group| group.mcp_id == entry.mcp_id);
            let mut group = match existing {
                Some(index) => groups[index].clone(),
                None => ZCodeMcpResourceSample {
                    mcp_id: entry.mcp_id.clone(),
                    instance_token: inner.instance_token.clone(),
                    sampled_at,
                    interval_ms,
                    process_count: 0,
                    rss_kb_total: 0.0,
                    rss_kb_max_process: 0.0,
                    cpu_time_ms_delta: 0.0,
                    uptime_minutes: 0,
                    platform: inner.options.platform,
                    arch: inner.options.arch,
                    logical_cpu_count: inner.logical_cpu_count,
                    total_memory_gb: inner.total_memory_gb,
                },
            };
            let mut baseline: HashMap<i64, i64> = HashMap::new();
            for sample in tree {
                // A shared or nested root counts once, so one OS process does not inflate the
                // application total.
                if !seen_pids.insert(sample.pid) {
                    continue;
                }
                group.process_count += 1;
                group.rss_kb_total += sample.rss_kb as f64;
                group.rss_kb_max_process = group.rss_kb_max_process.max(sample.rss_kb as f64);
                if let Some(cpu_time_ms) = sample.cpu_time_ms {
                    baseline.insert(sample.pid, cpu_time_ms);
                    let old = previous
                        .get(&entry.instance_id)
                        .and_then(|pids| pids.get(&sample.pid));
                    if let Some(old) = old {
                        group.cpu_time_ms_delta += (cpu_time_ms - old).max(0) as f64;
                    }
                }
            }
            next.insert(entry.instance_id.clone(), baseline);
            group.uptime_minutes = group
                .uptime_minutes
                .max(sampled_at.saturating_sub(entry.started_at) / 60_000);
            if group.process_count > 0 {
                match existing {
                    Some(index) => groups[index] = group,
                    None => groups.push(group),
                }
            }
        }
        {
            let mut baselines = relock(&inner.baselines);
            baselines.previous = next;
            baselines.previous_at = Some(sampled_at);
        }
        if !groups.is_empty()
            && let Some(handler) = &inner.options.on_resource_samples
        {
            // A failed notification cannot change the MCP lifecycle; a panic of the consumer
            // clears the baselines as a failed sample does in the original.
            let handler = handler.clone();
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(groups)));
            if outcome.is_err() {
                let mut baselines = relock(&inner.baselines);
                baselines.previous.clear();
                baselines.previous_at = None;
            }
        }
    }

    /// Starts the interval (once).
    pub fn start(&self) {
        let mut handle = relock(&self.inner.handle);
        if handle.is_some() {
            return;
        }
        let this = self.clone();
        // A timer that cannot be set must not block the MCP connection.
        if let Ok(started) = self.inner.timer.set_interval(
            Arc::new(move || this.sample_now()),
            ZCODE_MCP_RESOURCE_SAMPLE_INTERVAL_MS,
        ) {
            *handle = Some(started);
        }
    }

    /// Stops the interval; a sample in flight is discarded.
    pub fn stop(&self) {
        let inner = &self.inner;
        inner.generation.fetch_add(1, Ordering::SeqCst);
        {
            let mut baselines = relock(&inner.baselines);
            baselines.previous.clear();
            baselines.previous_at = None;
        }
        let active = relock(&inner.handle).take();
        if let Some(active) = active {
            // A failed clear does not block the exit; the generation already voids late
            // results.
            let _ = inner.timer.clear_interval(active);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_rt::FakeClock;

    fn probe_with(stat: &'static [(&'static str, &'static str)]) -> ProcessProbe {
        create_process_probe(CreateProcessProbeOptions {
            platform: Some("linux".to_string()),
            list_proc_directory: Some(Box::new(move || {
                Ok(stat
                    .iter()
                    .filter(|(path, _)| path.ends_with("/stat"))
                    .map(|(path, _)| path.split('/').nth(2).unwrap_or_default().to_string())
                    .collect())
            })),
            read_proc_file: Some(Box::new(move |path| {
                stat.iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, text)| text.to_string())
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            })),
            ..CreateProcessProbeOptions::default()
        })
    }

    #[test]
    fn no_processes_no_samples() {
        let got: Arc<Mutex<Vec<Vec<ZCodeMcpResourceSample>>>> = Arc::default();
        let sink = got.clone();
        let telemetry = create_mcp_resource_telemetry(McpResourceTelemetryOptions {
            arch: ZCodeMcpTelemetryArch::ALL[0],
            platform: ZCodeMcpTelemetryPlatform::Linux,
            clock: Arc::new(FakeClock::new(0)),
            get_processes: Box::new(Vec::new),
            on_resource_samples: Some(Arc::new(move |s| relock(&sink).push(s))),
            process_probe: Some(probe_with(&[])),
            logical_cpu_count: Some(4),
            total_memory_gb: Some(16),
            timer: None,
        });
        telemetry.sample_now();
        assert!(relock(&got).is_empty());
    }
}
