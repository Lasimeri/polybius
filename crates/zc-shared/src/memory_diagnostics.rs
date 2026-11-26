//! Port of `packages/shared/src/memoryDiagnostics.ts`: the shared pure logic of local process
//! memory diagnostic logs.
//!
//! The main / renderer / host / agent CLI processes each sample on their own, but the write
//! gate, the line format and the counter registry exist once, so four copies of the thresholds
//! cannot drift.
//!
//! Differences from the TypeScript: `Record<string, number>` counters are ordered
//! `(key, value)` pairs (JavaScript numbers, `NaN` included); the gate is a struct whose
//! `evaluate` takes `&mut self`; a provider that throws returns `Err`; the registry is shared
//! as an `Arc` and compares providers by `Arc` identity.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use serde::{Deserialize, Serialize};

use crate::errors::SharedError;

/// The process a sample comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySampleRole {
    /// `"main"`
    Main,
    /// `"renderer"`
    Renderer,
    /// `"utility_host"`
    UtilityHost,
    /// `"agent_node"`
    AgentNode,
}

impl MemorySampleRole {
    /// The role as written in the log line.
    pub fn as_str(self) -> &'static str {
        match self {
            MemorySampleRole::Main => "main",
            MemorySampleRole::Renderer => "renderer",
            MemorySampleRole::UtilityHost => "utility_host",
            MemorySampleRole::AgentNode => "agent_node",
        }
    }
}

/// Why a sample is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemorySampleWriteReason {
    /// `"first"`
    First,
    /// `"changed"`
    Changed,
    /// `"heartbeat"`
    Heartbeat,
}

impl MemorySampleWriteReason {
    /// The reason as written in the log line.
    pub fn as_str(self) -> &'static str {
        match self {
            MemorySampleWriteReason::First => "first",
            MemorySampleWriteReason::Changed => "changed",
            MemorySampleWriteReason::Heartbeat => "heartbeat",
        }
    }
}

/// The memory fields of a sample, in KB.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemorySampleFields {
    /// Resident set size.
    pub rss_kb: Option<f64>,
    /// Used heap.
    pub heap_used_kb: Option<f64>,
    /// Total heap.
    pub heap_total_kb: Option<f64>,
    /// External memory.
    pub external_kb: Option<f64>,
    /// Array buffers.
    pub array_buffers_kb: Option<f64>,
}

/// One sample.
#[derive(Debug, Clone, PartialEq)]
pub struct MemorySample {
    /// The memory fields.
    pub fields: MemorySampleFields,
    /// The process role.
    pub role: MemorySampleRole,
    /// `<provider>.<key>` to a value; only counts obtained by pure reads.
    pub counters: Vec<(String, f64)>,
}

/// The options of [`create_memory_sample_write_gate`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemorySampleWriteGateOptions {
    /// The change ratio of `heapUsedKb` against the last written value; 5% by default.
    pub heap_delta_ratio: Option<f64>,
    /// The change ratio of `rssKb` / `externalKb` against the last written value; 10% by
    /// default. On a real machine the host RSS jumped from 240 MB to 1.5 GB and `externalKb` to
    /// 1.3 GB while `heapUsed` barely moved; a gate that only looks at the heap took that minute
    /// for a heartbeat and silently dropped it, so native / external memory must count on its
    /// own.
    pub native_delta_ratio: Option<f64>,
    /// The heartbeat interval without changes; 5 minutes by default.
    pub heartbeat_ms: Option<f64>,
}

/// The sampling interval.
pub const MEMORY_SAMPLE_INTERVAL_MS: u64 = 60_000;
/// The default heap change ratio.
pub const MEMORY_SAMPLE_HEAP_DELTA_RATIO: f64 = 0.05;
/// The default native change ratio.
pub const MEMORY_SAMPLE_NATIVE_DELTA_RATIO: f64 = 0.1;
/// The default heartbeat interval.
pub const MEMORY_SAMPLE_HEARTBEAT_MS: u64 = 300_000;

/// The fixed memory fields in line order.
const MEMORY_FIELD_ORDER: [&str; 5] = [
    "rssKb",
    "heapUsedKb",
    "heapTotalKb",
    "externalKb",
    "arrayBuffersKb",
];

impl MemorySampleFields {
    fn get(&self, field: &str) -> Option<f64> {
        match field {
            "rssKb" => self.rss_kb,
            "heapUsedKb" => self.heap_used_kb,
            "heapTotalKb" => self.heap_total_kb,
            "externalKb" => self.external_kb,
            "arrayBuffersKb" => self.array_buffers_kb,
            _ => None,
        }
    }
}

fn counter(counters: &[(String, f64)], key: &str) -> Option<f64> {
    counters
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| *value)
}

/// `a[key] !== b[key]` over every key of either side (`NaN` differs from itself).
fn counters_differ(a: &[(String, f64)], b: &[(String, f64)]) -> bool {
    a.iter()
        .chain(b)
        .any(|(key, _)| match (counter(a, key), counter(b, key)) {
            (Some(x), Some(y)) => x != y,
            _ => true,
        })
}

fn exceeds_ratio(current: Option<f64>, previous: Option<f64>, ratio: f64) -> bool {
    match (current, previous) {
        (Some(current), Some(previous)) => (current - previous).abs() > previous.max(1.0) * ratio,
        _ => false,
    }
}

/// Decides which samples are written.
#[derive(Debug, Clone)]
pub struct MemorySampleWriteGate {
    heap_delta_ratio: f64,
    native_delta_ratio: f64,
    heartbeat_ms: f64,
    last_written: Option<MemorySample>,
    last_written_at: f64,
}

impl MemorySampleWriteGate {
    /// Whether to write this sample. `Some` means write, and the sample becomes the "last
    /// written" value.
    pub fn evaluate(
        &mut self,
        sample: &MemorySample,
        now_ms: f64,
    ) -> Option<MemorySampleWriteReason> {
        let reason = match &self.last_written {
            None => Some(MemorySampleWriteReason::First),
            Some(last) => {
                if exceeds_ratio(
                    sample.fields.heap_used_kb,
                    last.fields.heap_used_kb,
                    self.heap_delta_ratio,
                ) || exceeds_ratio(
                    sample.fields.rss_kb,
                    last.fields.rss_kb,
                    self.native_delta_ratio,
                ) || exceeds_ratio(
                    sample.fields.external_kb,
                    last.fields.external_kb,
                    self.native_delta_ratio,
                ) || counters_differ(&sample.counters, &last.counters)
                {
                    Some(MemorySampleWriteReason::Changed)
                } else if now_ms - self.last_written_at >= self.heartbeat_ms {
                    Some(MemorySampleWriteReason::Heartbeat)
                } else {
                    None
                }
            }
        };
        if reason.is_some() {
            self.last_written = Some(sample.clone());
            self.last_written_at = now_ms;
        }
        reason
    }
}

/// A write gate with the given thresholds.
pub fn create_memory_sample_write_gate(
    options: MemorySampleWriteGateOptions,
) -> MemorySampleWriteGate {
    MemorySampleWriteGate {
        heap_delta_ratio: options
            .heap_delta_ratio
            .unwrap_or(MEMORY_SAMPLE_HEAP_DELTA_RATIO),
        native_delta_ratio: options
            .native_delta_ratio
            .unwrap_or(MEMORY_SAMPLE_NATIVE_DELTA_RATIO),
        heartbeat_ms: options
            .heartbeat_ms
            .unwrap_or(MEMORY_SAMPLE_HEARTBEAT_MS as f64),
        last_written: None,
        last_written_at: 0.0,
    }
}

/// `Math.round`: halves round toward positive infinity.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// Bytes to rounded KB.
pub fn bytes_to_kb(bytes: f64) -> f64 {
    js_round(bytes / 1024.0)
}

/// The fields of Node's `process.memoryUsage()`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemoryUsage {
    /// Resident set size in bytes.
    pub rss: Option<f64>,
    /// Used heap in bytes.
    pub heap_used: Option<f64>,
    /// Total heap in bytes.
    pub heap_total: Option<f64>,
    /// External memory in bytes.
    pub external: Option<f64>,
    /// Array buffers in bytes.
    pub array_buffers: Option<f64>,
}

/// Converts `process.memoryUsage()` to KB fields; missing fields are left out.
pub fn memory_usage_to_sample_fields(usage: &MemoryUsage) -> MemorySampleFields {
    MemorySampleFields {
        rss_kb: usage.rss.map(bytes_to_kb),
        heap_used_kb: usage.heap_used.map(bytes_to_kb),
        heap_total_kb: usage.heap_total.map(bytes_to_kb),
        external_kb: usage.external.map(bytes_to_kb),
        array_buffers_kb: usage.array_buffers.map(bytes_to_kb),
    }
}

/// One `key=value` line: fixed memory fields first, then counters in lexical order, all
/// rounded. Example: `[memory] role=main reason=first rssKb=1 heapUsedKb=2 app.windows=1`.
pub fn format_memory_sample_line(sample: &MemorySample, reason: MemorySampleWriteReason) -> String {
    let mut parts = vec![
        "[memory]".to_owned(),
        format!("role={}", sample.role.as_str()),
        format!("reason={}", reason.as_str()),
    ];
    for field in MEMORY_FIELD_ORDER {
        if let Some(value) = sample.fields.get(field).filter(|value| value.is_finite()) {
            parts.push(format!(
                "{field}={}",
                zc_json::number::to_js_string(js_round(value))
            ));
        }
    }
    let mut keys: Vec<&String> = sample.counters.iter().map(|(key, _)| key).collect();
    keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    keys.dedup();
    for key in keys {
        if let Some(value) = counter(&sample.counters, key).filter(|value| value.is_finite()) {
            parts.push(format!(
                "{key}={}",
                zc_json::number::to_js_string(js_round(value))
            ));
        }
    }
    parts.join(" ")
}

/// A counter provider; it only reads.
pub type MemoryDiagnosticsProvider =
    Arc<dyn Fn() -> Result<Vec<(String, f64)>, SharedError> + Send + Sync>;

type ProviderList = Mutex<Vec<(String, MemoryDiagnosticsProvider)>>;

/// The counter registry.
#[derive(Default)]
pub struct MemoryDiagnosticsRegistry {
    providers: Arc<ProviderList>,
}

/// Removes a registration while it is still the registered one (`{ dispose() }`).
pub struct MemoryDiagnosticsRegistration {
    providers: Weak<ProviderList>,
    name: String,
    provider: MemoryDiagnosticsProvider,
}

fn lock(providers: &ProviderList) -> MutexGuard<'_, Vec<(String, MemoryDiagnosticsProvider)>> {
    providers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl MemoryDiagnosticsRegistration {
    /// Removes the registration only when it is still this provider.
    pub fn dispose(&self) {
        let Some(providers) = self.providers.upgrade() else {
            return;
        };
        let mut providers = lock(&providers);
        if let Some(index) = providers.iter().position(|(name, provider)| {
            *name == self.name && Arc::ptr_eq(provider, &self.provider)
        }) {
            providers.remove(index);
        }
    }
}

impl MemoryDiagnosticsRegistry {
    /// A later registration of the same name replaces the earlier one (keeping its position);
    /// the returned handle only removes the registration while it is still its own.
    pub fn register(
        &self,
        name: &str,
        provider: MemoryDiagnosticsProvider,
    ) -> MemoryDiagnosticsRegistration {
        {
            let mut providers = lock(&self.providers);
            match providers.iter_mut().find(|(existing, _)| existing == name) {
                Some(entry) => entry.1 = provider.clone(),
                None => providers.push((name.to_owned(), provider.clone())),
            }
        }
        MemoryDiagnosticsRegistration {
            providers: Arc::downgrade(&self.providers),
            name: name.to_owned(),
            provider,
        }
    }

    /// Calls each provider; keys get the `<name>.` prefix; a provider that fails only skips
    /// itself.
    pub fn collect(&self) -> Vec<(String, f64)> {
        let providers = lock(&self.providers).clone();
        let mut result: Vec<(String, f64)> = Vec::new();
        for (name, provider) in providers {
            // Diagnostic providers only read; a failing provider must not affect the other
            // counters or the business.
            let Ok(values) = provider() else {
                continue;
            };
            for (key, value) in values {
                if !value.is_finite() {
                    continue;
                }
                let full = format!("{name}.{key}");
                match result.iter_mut().find(|(existing, _)| *existing == full) {
                    Some(entry) => entry.1 = value,
                    None => result.push((full, value)),
                }
            }
        }
        result
    }
}

/// An empty registry.
pub fn create_memory_diagnostics_registry() -> MemoryDiagnosticsRegistry {
    MemoryDiagnosticsRegistry::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(pairs: &[(&str, f64)]) -> Vec<(String, f64)> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
    }

    fn base() -> MemorySample {
        MemorySample {
            fields: MemorySampleFields {
                rss_kb: Some(400_000.0),
                heap_used_kb: Some(100_000.0),
                ..MemorySampleFields::default()
            },
            role: MemorySampleRole::Main,
            counters: counters(&[("app.windows", 2.0), ("taskBus.leases", 0.0)]),
        }
    }

    fn with_fields(rss: Option<f64>, heap: Option<f64>, external: Option<f64>) -> MemorySample {
        let mut sample = base();
        sample.fields.rss_kb = rss;
        sample.fields.heap_used_kb = heap;
        sample.fields.external_kb = external;
        sample
    }

    fn gate() -> MemorySampleWriteGate {
        create_memory_sample_write_gate(MemorySampleWriteGateOptions::default())
    }

    // From test/memoryDiagnostics.test.ts.
    #[test]
    fn first_sample_is_written_and_small_heap_changes_are_not() {
        let mut gate = gate();
        assert_eq!(
            gate.evaluate(&base(), 0.0),
            Some(MemorySampleWriteReason::First)
        );
        let mut small = base();
        small.fields.heap_used_kb = Some(104_000.0);
        assert_eq!(gate.evaluate(&small, 60_000.0), None);
        small.fields.heap_used_kb = Some(96_000.0);
        assert_eq!(gate.evaluate(&small, 120_000.0), None);
    }

    #[test]
    fn rss_or_external_changes_over_ten_percent_are_written() {
        let mut gate = gate();
        gate.evaluate(
            &with_fields(Some(400_000.0), Some(100_000.0), Some(18_000.0)),
            0.0,
        );
        assert_eq!(
            gate.evaluate(
                &with_fields(Some(436_000.0), Some(100_000.0), Some(18_000.0)),
                60_000.0
            ),
            None
        );
        assert_eq!(
            gate.evaluate(
                &with_fields(Some(1_534_000.0), Some(100_000.0), Some(18_000.0)),
                120_000.0
            ),
            Some(MemorySampleWriteReason::Changed)
        );
        assert_eq!(
            gate.evaluate(
                &with_fields(Some(1_534_000.0), Some(100_000.0), Some(1_328_000.0)),
                180_000.0
            ),
            Some(MemorySampleWriteReason::Changed)
        );
    }

    #[test]
    fn heap_changes_move_the_baseline() {
        let mut gate = gate();
        gate.evaluate(&base(), 0.0);
        let mut sample = base();
        sample.fields.heap_used_kb = Some(106_000.0);
        assert_eq!(
            gate.evaluate(&sample, 60_000.0),
            Some(MemorySampleWriteReason::Changed)
        );
        sample.fields.heap_used_kb = Some(109_000.0);
        assert_eq!(gate.evaluate(&sample, 120_000.0), None);
    }

    #[test]
    fn counter_changes_and_heartbeats() {
        let mut gate = gate();
        gate.evaluate(&base(), 0.0);
        let mut sample = base();
        sample.counters = counters(&[("app.windows", 2.0), ("taskBus.leases", 1.0)]);
        assert_eq!(
            gate.evaluate(&sample, 60_000.0),
            Some(MemorySampleWriteReason::Changed)
        );
        sample.counters = counters(&[("app.windows", 2.0)]);
        assert_eq!(
            gate.evaluate(&sample, 120_000.0),
            Some(MemorySampleWriteReason::Changed)
        );

        let mut gate = self::gate();
        gate.evaluate(&base(), 0.0);
        assert_eq!(gate.evaluate(&base(), 240_000.0), None);
        assert_eq!(
            gate.evaluate(&base(), 300_000.0),
            Some(MemorySampleWriteReason::Heartbeat)
        );
        assert_eq!(gate.evaluate(&base(), 360_000.0), None);
        assert_eq!(
            gate.evaluate(&base(), 600_000.0),
            Some(MemorySampleWriteReason::Heartbeat)
        );
    }

    #[test]
    fn renderer_samples_gate_on_counters_and_heartbeats() {
        let mut gate = gate();
        let mut sample = MemorySample {
            fields: MemorySampleFields::default(),
            role: MemorySampleRole::Renderer,
            counters: counters(&[("shiki.tokensCache", 1.0)]),
        };
        assert_eq!(
            gate.evaluate(&sample, 0.0),
            Some(MemorySampleWriteReason::First)
        );
        assert_eq!(gate.evaluate(&sample, 60_000.0), None);
        sample.counters = counters(&[("shiki.tokensCache", 2.0)]);
        assert_eq!(
            gate.evaluate(&sample, 120_000.0),
            Some(MemorySampleWriteReason::Changed)
        );
    }

    #[test]
    fn line_format_rounds_and_sorts() {
        let sample = MemorySample {
            fields: MemorySampleFields {
                heap_used_kb: Some(1234.6),
                ..MemorySampleFields::default()
            },
            role: MemorySampleRole::Renderer,
            counters: counters(&[("zeta.b", 2.0), ("alpha.a", 1.4), ("alpha.nan", f64::NAN)]),
        };
        assert_eq!(
            format_memory_sample_line(&sample, MemorySampleWriteReason::Changed),
            "[memory] role=renderer reason=changed heapUsedKb=1235 alpha.a=1 zeta.b=2"
        );
        assert_eq!(js_round(-1.5), -1.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
    }

    #[test]
    fn usage_converts_to_rounded_kb() {
        assert_eq!(
            memory_usage_to_sample_fields(&MemoryUsage {
                rss: Some(2048.0),
                heap_used: Some(1536.0),
                heap_total: Some(4096.0),
                ..MemoryUsage::default()
            }),
            MemorySampleFields {
                rss_kb: Some(2.0),
                heap_used_kb: Some(2.0),
                heap_total_kb: Some(4.0),
                ..MemorySampleFields::default()
            }
        );
    }

    #[test]
    fn registry_skips_failing_providers_and_disposes_only_its_own() {
        let registry = create_memory_diagnostics_registry();
        registry.register(
            "ok",
            Arc::new(|| Ok(counters(&[("size", 3.0), ("bad", f64::INFINITY)]))),
        );
        registry.register(
            "boom",
            Arc::new(|| Err(SharedError::message("read failed"))),
        );
        assert_eq!(registry.collect(), counters(&[("ok.size", 3.0)]));

        let registry = create_memory_diagnostics_registry();
        let first = registry.register("x", Arc::new(|| Ok(counters(&[("v", 1.0)]))));
        registry.register("x", Arc::new(|| Ok(counters(&[("v", 2.0)]))));
        first.dispose();
        assert_eq!(registry.collect(), counters(&[("x.v", 2.0)]));
    }
}
