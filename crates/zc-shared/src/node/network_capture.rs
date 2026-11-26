//! Port of `packages/shared/src/node/networkCapture.ts`: the in-process capture of outgoing
//! network requests for diagnostics.
//!
//! Differences from the TypeScript:
//! - Node publishes request creation on `diagnostics_channel` (`undici:request:create`,
//!   `http.client.request.start`); the Rust HTTP stack has no such bus, so the client calls
//!   [`NodeNetworkCapture::record_undici_request`] / [`NodeNetworkCapture::record_http_request`]
//!   (the two subscribers, same URL reconstruction) while a capture is on. The subscription
//!   state is the capture id itself.
//! - `AsyncLocalStorage` exclusion is a thread-local flag set by [`without_network_capture`].
//! - The 250 ms flush timer runs on the given `Clock`; `Date.now()` is `clock.wall_ms()`.

use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use zc_net::url::Url;
use zc_rt::{Clock, Scheduled};

use crate::network_capture::{
    NetworkCaptureBatch, NetworkProcessType, NetworkRequestRecord, sanitize_network_capture_url,
};

thread_local! {
    static EXCLUDED: Cell<bool> = const { Cell::new(false) };
}

/// Restores the previous exclusion flag when dropped.
struct ExclusionGuard {
    previous: bool,
}

impl Drop for ExclusionGuard {
    fn drop(&mut self) {
        EXCLUDED.with(|flag| flag.set(self.previous));
    }
}

/// MCP's HTTP / SSE / OAuth requests share this context; it does not change the proxy or
/// certificate policy of the original request.
pub fn without_network_capture<T>(operation: impl FnOnce() -> T) -> T {
    let previous = EXCLUDED.with(|flag| flag.replace(true));
    let _guard = ExclusionGuard { previous };
    operation()
}

/// The batch consumer.
pub type NetworkCaptureBatchHandler = Box<dyn Fn(NetworkCaptureBatch) + Send + Sync>;

#[derive(Default)]
struct CaptureState {
    capture_id: Option<String>,
    records: Vec<NetworkRequestRecord>,
    dropped: u64,
    timer: Option<Scheduled>,
}

struct CaptureInner {
    process_type: NetworkProcessType,
    on_batch: NetworkCaptureBatchHandler,
    clock: Arc<dyn Clock>,
    state: Mutex<CaptureState>,
}

impl CaptureInner {
    fn state(&self) -> MutexGuard<'_, CaptureState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn flush(&self) {
        let batch = {
            let mut state = self.state();
            state.timer = None;
            let Some(capture_id) = state.capture_id.clone() else {
                return;
            };
            NetworkCaptureBatch {
                capture_id,
                records: std::mem::take(&mut state.records),
                dropped: std::mem::take(&mut state.dropped),
            }
        };
        // A diagnostic consumer that exits or fails must not break business requests; the
        // callback runs without the lock.
        (self.on_batch)(batch);
    }
}

/// A capture that only listens to request creation; while off it holds no listener or timer
/// and reads no stream.
#[derive(Clone)]
pub struct NodeNetworkCapture {
    inner: Arc<CaptureInner>,
}

/// Creates a capture for this process.
pub fn create_node_network_capture(
    process_type: NetworkProcessType,
    on_batch: NetworkCaptureBatchHandler,
    clock: Arc<dyn Clock>,
) -> NodeNetworkCapture {
    NodeNetworkCapture {
        inner: Arc::new(CaptureInner {
            process_type,
            on_batch,
            clock,
            state: Mutex::new(CaptureState::default()),
        }),
    }
}

/// `new URL(path, origin)` with the websocket scheme when the request is an upgrade.
fn request_url(path: &str, origin: &str, websocket: bool) -> Option<String> {
    let base = Url::parse(origin).ok()?;
    let url = Url::parse_with_base(path, Some(&base)).ok()?;
    if !websocket {
        return Some(url.href());
    }
    let href = url.href();
    let rest = &href[url.scheme().len()..];
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    Url::parse(&format!("{scheme}{rest}"))
        .ok()
        .map(|rewritten| rewritten.href())
}

impl NodeNetworkCapture {
    /// Starts (a new id), switches or stops (`None`) the capture; pending records are dropped.
    pub fn set_capture_id(&self, next: Option<&str>) {
        let mut state = self.inner.state();
        if state.capture_id.as_deref() == next {
            return;
        }
        state.timer = None;
        state.records.clear();
        state.dropped = 0;
        state.capture_id = next.map(str::to_owned);
    }

    /// Records one request (the shared body of both subscribers).
    pub fn record(&self, method: &str, raw_url: &str) {
        if EXCLUDED.with(Cell::get) || method == "CONNECT" {
            return;
        }
        let mut state = self.inner.state();
        if state.capture_id.is_none() {
            return;
        }
        if state.records.len() >= 100 {
            state.dropped += 1;
            return;
        }
        let Some(url) = sanitize_network_capture_url(raw_url) else {
            return;
        };
        state.records.push(NetworkRequestRecord {
            timestamp: u64::try_from(self.inner.clock.wall_ms()).unwrap_or(0),
            process_type: self.inner.process_type,
            pid: u64::from(std::process::id()),
            method: zc_json::utf16::slice(method, 0, 32),
            url,
        });
        if state.timer.is_none() {
            let weak: Weak<CaptureInner> = Arc::downgrade(&self.inner);
            state.timer = Some(self.inner.clock.schedule(
                Duration::from_millis(250),
                Box::new(move || {
                    if let Some(inner) = weak.upgrade() {
                        inner.flush();
                    }
                }),
            ));
        }
    }

    /// The `undici:request:create` subscriber: the request's `path` resolved against its
    /// `origin`, with the websocket scheme for an upgrade. Unrecognized metadata is ignored.
    pub fn record_undici_request(
        &self,
        method: &str,
        origin: &str,
        path: &str,
        upgrade: Option<&str>,
    ) {
        let websocket = upgrade.is_some_and(|upgrade| upgrade.to_lowercase() == "websocket");
        if let Some(url) = request_url(path, origin, websocket) {
            self.record(method, &url);
        }
    }

    /// The `http.client.request.start` subscriber: a forward proxy's path is already an
    /// absolute URL; the proxy address is never taken for the target.
    pub fn record_http_request(
        &self,
        method: &str,
        protocol: &str,
        host: &str,
        path: &str,
        upgrade: Option<&str>,
    ) {
        let websocket = upgrade.is_some_and(|upgrade| upgrade.to_lowercase() == "websocket");
        if let Some(url) = request_url(path, &format!("{protocol}//{host}"), websocket) {
            self.record(method, &url);
        }
    }
}

#[cfg(test)]
mod tests {
    use zc_rt::FakeClock;

    use super::*;

    fn capture(
        clock: Arc<FakeClock>,
    ) -> (NodeNetworkCapture, Arc<Mutex<Vec<NetworkCaptureBatch>>>) {
        let batches: Arc<Mutex<Vec<NetworkCaptureBatch>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = batches.clone();
        let capture = create_node_network_capture(
            NetworkProcessType::Main,
            Box::new(move |batch| sink.lock().unwrap_or_else(|p| p.into_inner()).push(batch)),
            clock,
        );
        (capture, batches)
    }

    #[test]
    fn records_only_while_on_and_flushes_after_250_ms() {
        let clock = Arc::new(FakeClock::new(1_000));
        let (capture, batches) = capture(clock.clone());
        capture.record("GET", "https://example.com/a");
        capture.set_capture_id(Some("c1"));
        capture.record_undici_request("GET", "https://example.com", "/b?x=1", None);
        capture.record_http_request("GET", "http:", "example.com:8080", "/ws", Some("WebSocket"));
        capture.record("CONNECT", "https://example.com/c");
        without_network_capture(|| capture.record("GET", "https://example.com/d"));
        clock.advance(Duration::from_millis(249));
        assert!(batches.lock().unwrap_or_else(|p| p.into_inner()).is_empty());
        clock.advance(Duration::from_millis(1));
        let batches = batches.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].capture_id, "c1");
        assert_eq!(batches[0].records.len(), 2);
        assert!(
            batches[0].records[1]
                .url
                .starts_with("ws://example.com:8080/ws")
        );
    }

    #[test]
    fn caps_records_and_resets_on_switch() {
        let clock = Arc::new(FakeClock::new(0));
        let (capture, batches) = capture(clock.clone());
        capture.set_capture_id(Some("c1"));
        for index in 0..105 {
            capture.record("GET", &format!("https://example.com/{index}"));
        }
        clock.advance(Duration::from_millis(250));
        {
            let batches = batches.lock().unwrap_or_else(|p| p.into_inner());
            assert_eq!(batches[0].records.len(), 100);
            assert_eq!(batches[0].dropped, 5);
        }
        capture.record("GET", "https://example.com/x");
        capture.set_capture_id(None);
        clock.advance(Duration::from_millis(500));
        assert_eq!(batches.lock().unwrap_or_else(|p| p.into_inner()).len(), 1);
    }
}
