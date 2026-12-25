//! Port of `packages/services/src/providers/api/nodeApiNetwork.ts` (252 lines).
//!
//! The network setup of the host's API requests: a proxy, a list of hosts that go past it, and an
//! extra CA certificate. The options are read once, at the first request; each route (a proxy or
//! none, with its CA file) gets one dispatcher, which keeps its connections until the transport is
//! disposed. A request without proxy and CA file goes the direct way, and a dispose does not touch
//! it.
//!
//! [`HostDispatcher`] is the port's form of the original's two test dependencies, `createDispatcher`
//! and `fetchWithDispatcher`; `fetch_direct` stands for `globalThis.fetch`.
//!
//! RECORDED DEVIATIONS:
//! - A plain-http target behind a proxy: the original opens a tunnel (`CONNECT`), this port's
//!   network layer sends the absolute form (row `first-line`, http). So the answer of a proxy that
//!   refuses is a response here and an error there.
//! - A proxy that closes without a word is dialled again and again by the original (rows
//!   `first-line`, closes); here the request fails with one error.
//! - The roots beside a custom CA are the bundled ones of this port, not node's.
//! - A body that has arrived whole and is not read holds nothing up in the original (row `wire`,
//!   nothing, disposeAndWait). Here `dispose_and_wait` waits until that response is read or
//!   dropped, or until its token fires: a socket says nothing about bytes nobody has asked for.
//! - What `dispose` ends on the wire is a cancellation (`CancelReason::Shutdown`), of a head and of
//!   a body alike; the original fails with "The client is destroyed" (rows `wire`, dispose).
//! - The options and the dispatchers are made on threads of their own, for all requests that wait
//!   for them. The token of a request ends its wait, not that work; the original looks at the
//!   signal only when the request goes out.
//!
//! Other differences:
//! - A connection that ends in the TLS handshake has the code `UND_ERR_SOCKET` where the original's
//!   is `ECONNRESET` (rows `ca`, https): the network layer does not name that phase.
//! - `dispose_and_wait` takes a token: when it fires, the wait ends and the closing goes on.
//! - `generation` has no counterpart: it moves only in a dispose, and `disposed` never goes back.
//! - Lines 153 to 164 have no counterpart: a dispose empties the map in the step that sets
//!   `disposed`, so their second condition cannot hold (read, not probed). A dispatcher that is
//!   still being made is closed all the same (rows `dispose-in-create`, `wait-in-create`).
//! - The running requests are counted by the transport, under the lock that a dispose takes: a
//!   request is counted before the dispose, and waited for, or it is refused.
//!
//! The CA file: an empty file, one without a certificate and one with a broken certificate all
//! count as no CA (rows `ca`); a missing file fails the request before anything is dialled. READ,
//! NOT PROBED: a file with one good and one broken certificate loses the good one here, and the
//! connection is then refused, never trusted wrongly; a path that is a directory fails with `open`
//! in its text.
//!
//! No Debug: the options, the route, the dependencies and the transport, for a proxy's address can
//! hold a user name and a password; that of [`HostApiNetworkError`] names its variant alone. No
//! text made here names an address.
//!
//! Proven by the rows of lanes/t26/api_network_probe.out (node 26.15.0 with undici 6.24.1; 24.14.0,
//! which the original pins, is not measured).

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use zc_json::number::is_js_whitespace;
use zc_libs::fsx::FsxError;
use zc_net::client::{Client, ClientOptions};
use zc_net::error::NetError;
use zc_net::fetch::{FetchRequest, FetchResponse, fetch};
use zc_net::proxy::ProxyConfig;
use zc_net::tls::TlsConfig;
use zc_net::url::Url;
use zc_rt::{CancelGuard, CancelReason, CancelToken, registry};
use zc_shared::errors::SharedError;

/// The network settings of the host. An empty text counts as absent.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HostApiNetworkOptions {
    /// The proxy: a URL, or `host:port` for an http proxy.
    pub http_proxy: Option<String>,
    /// The hosts that go past the proxy, separated by commas or white space.
    pub no_proxy: Option<String>,
    /// The file of an extra CA certificate.
    pub ca_cert_path: Option<String>,
}

/// The way of one request.
#[derive(Clone, PartialEq, Eq)]
pub enum HostProxyRoute {
    /// To the target itself.
    Direct {
        /// A rule of the no-proxy list matched.
        no_proxy_matched: bool,
    },
    /// Through a proxy.
    Proxy {
        /// Its address, normalized.
        proxy_url: String,
    },
    /// The configured proxy cannot be used; the request must fail.
    Invalid {
        /// Why, without the address.
        reason: String,
    },
}

/// Why a request through a [`HostApiNetworkTransport`] failed.
pub enum HostApiNetworkError {
    /// The transport, its options or its CA file; or a wait that was cancelled.
    Shared(SharedError),
    /// The network.
    Net(NetError),
}

impl HostApiNetworkError {
    /// True when the work was cancelled, which is never shown as a failure.
    pub fn is_cancelled(&self) -> bool {
        match self {
            HostApiNetworkError::Shared(error) => error.is_cancelled(),
            HostApiNetworkError::Net(error) => error.is_cancelled(),
        }
    }
}

impl fmt::Display for HostApiNetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostApiNetworkError::Shared(error) => error.fmt(f),
            HostApiNetworkError::Net(error) => error.fmt(f),
        }
    }
}

impl fmt::Debug for HostApiNetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HostApiNetworkError::Shared(_) => "Shared(..)",
            HostApiNetworkError::Net(_) => "Net(..)",
        })
    }
}

impl std::error::Error for HostApiNetworkError {}

impl From<SharedError> for HostApiNetworkError {
    fn from(error: SharedError) -> Self {
        HostApiNetworkError::Shared(error)
    }
}

impl From<CancelReason> for HostApiNetworkError {
    fn from(reason: CancelReason) -> Self {
        HostApiNetworkError::Shared(SharedError::Cancelled(reason))
    }
}

impl From<NetError> for HostApiNetworkError {
    fn from(error: NetError) -> Self {
        HostApiNetworkError::Net(error)
    }
}

fn disposed() -> SharedError {
    SharedError::message("Host API network transport has been disposed")
}

/// The default roots and the custom CA after them. A custom CA replaces the default roots of a TLS
/// client instead of joining them; without the default roots, a public certificate that the
/// company's proxy has not signed anew would lose its chain of trust.
pub fn merge_host_api_ca_certificates(custom_ca: &str, default_ca: &[&str]) -> Vec<String> {
    default_ca
        .iter()
        .copied()
        .chain([custom_ca])
        .map(str::to_owned)
        .collect()
}

/// What follows `<scheme>://`, when the text begins so: `first` judges the first character of the
/// scheme, `rest` the others, to which `+`, `.` and `-` belong always.
fn after_scheme(text: &str, first: fn(char) -> bool, rest: fn(char) -> bool) -> Option<&str> {
    let (scheme, tail) = text.split_once("://")?;
    let mut characters = scheme.chars();
    let begins = characters.next().is_some_and(first);
    (begins && characters.all(|it| rest(it) || matches!(it, '+' | '.' | '-'))).then_some(tail)
}

fn normalize_proxy_url(value: &str) -> Option<String> {
    let word = |it: char| it.is_ascii_alphanumeric() || it == '_';
    let url = if after_scheme(value, word, word).is_some() {
        Url::parse(value)
    } else {
        Url::parse(&format!("http://{value}"))
    }
    .ok()?;
    let usable = !url.hostname().is_empty() && matches!(url.scheme(), "http" | "https");
    usable.then(|| url.href())
}

fn matches_no_proxy(url: &Url, value: Option<&str>) -> bool {
    let host = url.hostname().to_lowercase();
    let port = url.port_or_default().map(|port| port.to_string());
    value
        .unwrap_or_default()
        .split(|it| is_js_whitespace(it) || it == ',')
        .any(|rule| {
            let rule = rule.to_lowercase();
            if rule == "*" {
                return true;
            }
            let letter = |it: char| it.is_ascii_lowercase();
            let letter_or_digit = |it: char| it.is_ascii_lowercase() || it.is_ascii_digit();
            let rule = after_scheme(&rule, letter, letter_or_digit).unwrap_or(&rule);
            let mut parts = rule.split(':');
            let name = parts.next().unwrap_or_default();
            let name = match name.strip_prefix('*') {
                Some(rest) => rest.strip_prefix('.').unwrap_or(rest),
                None => name,
            };
            let name = name.strip_prefix('.').unwrap_or(name);
            if name.is_empty() {
                return false;
            }
            let host_matches = host
                .strip_suffix(name)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'));
            let rule_port = parts.next().filter(|it| !it.is_empty());
            host_matches && rule_port.is_none_or(|it| Some(it) == port.as_deref())
        })
}

/// The way of a request to `request_url`. An address that is no http or https URL goes direct and
/// fails there.
pub fn resolve_host_proxy_for_url(
    request_url: &str,
    options: &HostApiNetworkOptions,
) -> HostProxyRoute {
    let direct = HostProxyRoute::Direct {
        no_proxy_matched: false,
    };
    let Ok(url) = Url::parse(request_url) else {
        return direct;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return direct;
    }
    if matches_no_proxy(&url, options.no_proxy.as_deref()) {
        return HostProxyRoute::Direct {
            no_proxy_matched: true,
        };
    }
    let configured = options.http_proxy.as_deref().unwrap_or_default();
    let configured = configured.trim_matches(is_js_whitespace);
    if configured.is_empty() {
        return direct;
    }
    match normalize_proxy_url(configured) {
        Some(proxy_url) => HostProxyRoute::Proxy { proxy_url },
        None => HostProxyRoute::Invalid {
            reason: "Configured Host proxy URL is invalid".to_owned(),
        },
    }
}

/// The connections of one route.
pub trait HostDispatcher: Send + Sync {
    /// Sends one request and answers when its head has arrived.
    fn fetch(
        &self,
        request: FetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, HostApiNetworkError>;

    /// Closes the connections. The transport calls it when no request is running any more, and
    /// hands in no request after it.
    fn close(&self) -> Result<(), SharedError>;

    /// Ends the running requests and closes the connections, without a wait.
    fn destroy(&self) -> Result<(), SharedError>;
}

/// Reads the options; called at the first request, and again after a failure.
pub type ResolveHostApiNetworkOptions =
    Arc<dyn Fn() -> Result<HostApiNetworkOptions, SharedError> + Send + Sync>;

/// Makes the dispatcher of a route that is not `Invalid`, with its CA file.
pub type CreateHostDispatcher = Arc<
    dyn Fn(&HostProxyRoute, Option<&str>) -> Result<Arc<dyn HostDispatcher>, SharedError>
        + Send
        + Sync,
>;

/// Sends a request that needs no dispatcher.
pub type FetchDirect = Arc<
    dyn Fn(FetchRequest, &CancelToken) -> Result<FetchResponse, HostApiNetworkError> + Send + Sync,
>;

/// What a test puts in the place of the network.
#[derive(Default)]
pub struct HostApiNetworkTransportDependencies {
    /// In the place of the dispatchers over the network.
    pub create_dispatcher: Option<CreateHostDispatcher>,
    /// In the place of the direct way.
    pub fetch_direct: Option<FetchDirect>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A value that threads wait for.
struct Watched<T> {
    value: Mutex<T>,
    changed: Condvar,
}

impl<T: Send + 'static> Watched<T> {
    fn new(value: T) -> Arc<Watched<T>> {
        Arc::new(Watched {
            value: Mutex::new(value),
            changed: Condvar::new(),
        })
    }

    fn update(&self, change: impl FnOnce(&mut T)) {
        change(&mut lock(&self.value));
        self.changed.notify_all();
    }

    /// Waits until `ready` answers, or until `cancel` fires.
    fn wait_for<R>(
        self: &Arc<Self>,
        cancel: &CancelToken,
        ready: impl Fn(&T) -> Option<R>,
    ) -> Result<R, CancelReason> {
        let waiter = Arc::clone(self);
        let _link = cancel.on_cancel(move |_| waiter.update(|_| {}));
        let mut value = lock(&self.value);
        loop {
            if let Some(answer) = ready(&value) {
                return Ok(answer);
            }
            if let Some(reason) = cancel.reason() {
                return Err(reason);
            }
            value = self
                .changed
                .wait(value)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// Something that is made once for all who wait for it: `None` until it is there or has failed.
type Setup<T> = Watched<Option<Result<T, SharedError>>>;

/// Runs `work`; a panic becomes an error, so that nobody waits for an answer that never comes.
fn guarded<T>(work: impl FnOnce() -> Result<T, SharedError>) -> Result<T, SharedError> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(SharedError::message("Host API network setup panicked")))
}

/// The dispatcher over the network: `Agent` and `ProxyAgent` of the original.
struct ClientDispatcher {
    client: Client,
    destroyed: CancelToken,
}

fn follow(parent: &CancelToken, child: &CancelToken) -> CancelGuard {
    let child = child.clone();
    parent.on_cancel(move |reason| {
        child.cancel(reason.clone());
    })
}

impl HostDispatcher for ClientDispatcher {
    fn fetch(
        &self,
        request: FetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, HostApiNetworkError> {
        let token = CancelToken::new();
        let links = [follow(cancel, &token), follow(&self.destroyed, &token)];
        let response = fetch(&self.client, request, &token)?;
        // The token and its two links must live as long as the body: the network layer holds the
        // token weakly. A response that is handed on as it is takes them along.
        Ok(response.on_body_end(move || drop((links, token))))
    }

    fn close(&self) -> Result<(), SharedError> {
        self.client.close_idle();
        Ok(())
    }

    fn destroy(&self) -> Result<(), SharedError> {
        self.destroyed.cancel(CancelReason::Shutdown);
        self.client.close_idle();
        Ok(())
    }
}

fn create_dispatcher(
    route: &HostProxyRoute,
    ca_cert_path: Option<&str>,
) -> Result<Arc<dyn HostDispatcher>, SharedError> {
    let custom_ca = match ca_cert_path {
        Some(path) => Some(std::fs::read(path).map_err(|error| {
            let error = FsxError::System {
                error,
                syscall: "open",
                path: PathBuf::from(path),
            };
            SharedError::message(error.to_string())
        })?),
        None => None,
    };
    let proxy = match route {
        HostProxyRoute::Proxy { proxy_url } => {
            Some(ProxyConfig::from_settings(Some(proxy_url), None))
        }
        HostProxyRoute::Direct { .. } | HostProxyRoute::Invalid { .. } => None,
    };
    let client = Client::new(ClientOptions {
        proxy,
        tls: custom_ca.and_then(|pem| TlsConfig::new(Some(&pem)).ok()),
        ..ClientOptions::default()
    });
    Ok(Arc::new(ClientDispatcher {
        client,
        destroyed: CancelToken::new(),
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DisposeMode {
    Close,
    Destroy,
}

/// The proxy and the CA file of a dispatcher.
type DispatcherKey = (Option<String>, Option<String>);

/// One route's dispatcher. Clones are handles to the same one.
#[derive(Clone)]
struct RouteEntry {
    dispatcher: Arc<Setup<Arc<dyn HostDispatcher>>>,
    running: Arc<Watched<usize>>,
}

/// One running request of a [`RouteEntry`], until it is dropped.
struct RunningRequest(Arc<Watched<usize>>);

impl Drop for RunningRequest {
    fn drop(&mut self) {
        self.0.update(|running| *running -= 1);
    }
}

#[derive(Default)]
struct TransportState {
    options: Option<Arc<Setup<Arc<HostApiNetworkOptions>>>>,
    /// In the order in which they were asked for.
    dispatchers: Vec<(DispatcherKey, RouteEntry)>,
    /// Set by the first dispose: how many dispatchers are still to be closed.
    disposal: Option<Arc<Watched<usize>>>,
}

struct TransportShared {
    resolve_options: ResolveHostApiNetworkOptions,
    create_dispatcher: CreateHostDispatcher,
    fetch_direct: FetchDirect,
    state: Mutex<TransportState>,
}

/// Sends the host's API requests by its network settings.
pub struct HostApiNetworkTransport {
    shared: Arc<TransportShared>,
}

/// Makes the transport; the options are read at the first request.
pub fn create_host_api_network_transport(
    resolve_options: ResolveHostApiNetworkOptions,
    dependencies: HostApiNetworkTransportDependencies,
) -> HostApiNetworkTransport {
    let fetch_direct = dependencies.fetch_direct.unwrap_or_else(|| {
        let client = Client::new(ClientOptions::default());
        Arc::new(move |request, cancel| Ok(fetch(&client, request, cancel)?))
    });
    HostApiNetworkTransport {
        shared: Arc::new(TransportShared {
            resolve_options,
            create_dispatcher: dependencies
                .create_dispatcher
                .unwrap_or_else(|| Arc::new(create_dispatcher)),
            fetch_direct,
            state: Mutex::default(),
        }),
    }
}

impl HostApiNetworkTransport {
    /// Sends one request and answers when its head has arrived; `cancel` governs the body too.
    pub fn fetch(
        &self,
        request: FetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, HostApiNetworkError> {
        let options = self.options()?.wait_for(cancel, Option::clone)??;
        self.check_not_disposed()?;
        let route = resolve_host_proxy_for_url(&request.url, &options);
        let ca_cert_path = options.ca_cert_path.clone().filter(|it| !it.is_empty());
        let proxy_url = match &route {
            HostProxyRoute::Invalid { reason } => {
                return Err(SharedError::message(reason.as_str()).into());
            }
            HostProxyRoute::Direct { .. } if ca_cert_path.is_none() => {
                return (self.shared.fetch_direct)(request, cancel);
            }
            HostProxyRoute::Direct { .. } => None,
            HostProxyRoute::Proxy { proxy_url } => Some(proxy_url.clone()),
        };
        let entry = self.dispatcher((proxy_url, ca_cert_path), route)?;
        let dispatcher = entry.dispatcher.wait_for(cancel, Option::clone)??;
        let running = self.admit(&entry)?;
        let response = dispatcher.fetch(request, cancel)?;
        // The request runs until its body has ended, wherever the response is handed on to.
        Ok(response.on_body_end(move || drop(running)))
    }

    fn check_not_disposed(&self) -> Result<(), SharedError> {
        match lock(&self.shared.state).disposal {
            Some(_) => Err(disposed()),
            None => Ok(()),
        }
    }

    /// Counts a request in, under the lock that a dispose takes to set its mark: a request is
    /// counted before the dispose begins, and is waited for, or it is refused.
    fn admit(&self, entry: &RouteEntry) -> Result<RunningRequest, SharedError> {
        let state = lock(&self.shared.state);
        if state.disposal.is_some() {
            return Err(disposed());
        }
        entry.running.update(|running| *running += 1);
        Ok(RunningRequest(Arc::clone(&entry.running)))
    }

    /// The options, read once for all. A failed read counts for those who wait for it and is
    /// forgotten: a short fault at the start must not lock the API for good.
    fn options(&self) -> Result<Arc<Setup<Arc<HostApiNetworkOptions>>>, SharedError> {
        let setup = {
            let mut state = lock(&self.shared.state);
            if state.disposal.is_some() {
                return Err(disposed());
            }
            if let Some(setup) = &state.options {
                return Ok(Arc::clone(setup));
            }
            Arc::clone(state.options.insert(Watched::new(None)))
        };
        let (shared, target) = (Arc::clone(&self.shared), Arc::clone(&setup));
        registry::spawn("host-api-options", move || {
            let outcome = guarded(|| (shared.resolve_options)()).map(Arc::new);
            if outcome.is_err() {
                lock(&shared.state).options = None;
            }
            target.update(|answer| *answer = Some(outcome));
        });
        Ok(setup)
    }

    /// The dispatcher of a route, made once for all; a failure is forgotten like that of the
    /// options, and no request falls back to the direct way.
    fn dispatcher(
        &self,
        key: DispatcherKey,
        route: HostProxyRoute,
    ) -> Result<RouteEntry, SharedError> {
        let entry = RouteEntry {
            dispatcher: Watched::new(None),
            running: Watched::new(0),
        };
        let ca_cert_path = key.1.clone();
        {
            let mut state = lock(&self.shared.state);
            if state.disposal.is_some() {
                return Err(disposed());
            }
            if let Some((_, entry)) = state.dispatchers.iter().find(|(it, _)| *it == key) {
                return Ok(entry.clone());
            }
            state.dispatchers.push((key, entry.clone()));
        }
        let (shared, target) = (Arc::clone(&self.shared), Arc::clone(&entry.dispatcher));
        registry::spawn("host-api-dispatcher", move || {
            let outcome = guarded(|| (shared.create_dispatcher)(&route, ca_cert_path.as_deref()));
            if outcome.is_err() {
                lock(&shared.state)
                    .dispatchers
                    .retain(|(_, entry)| !Arc::ptr_eq(&entry.dispatcher, &target));
            }
            target.update(|answer| *answer = Some(outcome));
        });
        Ok(entry)
    }

    /// The first call decides the mode; every call answers the count of the same closing.
    fn start_dispose(&self, mode: DisposeMode) -> Arc<Watched<usize>> {
        let (entries, left) = {
            let mut state = lock(&self.shared.state);
            if let Some(left) = &state.disposal {
                return Arc::clone(left);
            }
            let entries = std::mem::take(&mut state.dispatchers);
            let left = Watched::new(entries.len());
            state.disposal = Some(Arc::clone(&left));
            (entries, left)
        };
        for (_, entry) in entries {
            let left = Arc::clone(&left);
            // A failure to close is nobody's: the transport is gone either way.
            let release = move |made: Result<Arc<dyn HostDispatcher>, SharedError>| {
                let _ = guarded(|| match mode {
                    DisposeMode::Close => made?.close(),
                    DisposeMode::Destroy => made?.destroy(),
                });
                left.update(|left| *left -= 1);
            };
            let made = lock(&entry.dispatcher.value).clone();
            match made {
                Some(made) if mode == DisposeMode::Destroy => release(made),
                _ => {
                    registry::spawn("host-api-dispose", move || {
                        let never = CancelToken::new();
                        let made = entry.dispatcher.wait_for(&never, Option::clone);
                        if mode == DisposeMode::Close {
                            let ended = |running: &usize| (*running == 0).then_some(());
                            let _ = entry.running.wait_for(&never, ended);
                        }
                        release(made.unwrap_or_else(|reason| Err(reason.into())));
                    });
                }
            }
        }
        left
    }

    /// Ends the transport and every request that goes through a dispatcher, without a wait.
    pub fn dispose(&self) {
        self.start_dispose(DisposeMode::Destroy);
    }

    /// Ends the transport and waits until the requests that go through a dispatcher have ended,
    /// their bodies included. When an earlier `dispose` has begun, waits for that one.
    pub fn dispose_and_wait(&self, cancel: &CancelToken) -> Result<(), SharedError> {
        self.start_dispose(DisposeMode::Close)
            .wait_for(cancel, |left| (*left == 0).then_some(()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zc_rt::{Scheduled, SystemClock};
    use zc_shared::api::{ApiClient, ApiRequestInit};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/api_network_probe.out");
    const CA_FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../lanes/t26/api_network/");

    /// The limit of every wait in these tests.
    const LIMIT: Duration = Duration::from_secs(10);

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    fn texts(value: &Value) -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(text)
            .collect()
    }

    fn options_of(row: &Value) -> HostApiNetworkOptions {
        HostApiNetworkOptions {
            http_proxy: text(&row["options"]["httpProxy"]),
            no_proxy: text(&row["options"]["noProxy"]),
            ca_cert_path: text(&row["options"]["caCertPath"]),
        }
    }

    /// A token that fires at the limit.
    fn limited() -> (CancelToken, Scheduled) {
        CancelToken::new().with_deadline(&SystemClock::new(), LIMIT)
    }

    fn until(what: &str, ready: impl Fn() -> bool) {
        let end = Instant::now() + LIMIT;
        while !ready() {
            assert!(Instant::now() < end, "never came: {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn sorted(mut events: Vec<String>) -> Vec<String> {
        events.sort();
        events
    }

    #[test]
    fn the_custom_ca_joins_the_default_roots() {
        let rows = rows("merge");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let defaults = texts(&row["defaults"]);
            let defaults: Vec<&str> = defaults.iter().map(String::as_str).collect();
            let custom = text(&row["custom"]).expect("custom");
            assert_eq!(
                merge_host_api_ca_certificates(&custom, &defaults),
                texts(&row["answer"])
            );
        }
    }

    #[test]
    fn a_request_takes_the_way_the_original_gives_it() {
        let rows = rows("route");
        assert_eq!(rows.len(), 81);
        // The rows hold addresses with a password: a failure names the numbers alone.
        let mut different = Vec::new();
        for (number, row) in rows.iter().enumerate() {
            let url = text(&row["url"]).expect("url");
            let answer = match resolve_host_proxy_for_url(&url, &options_of(row)) {
                HostProxyRoute::Direct {
                    no_proxy_matched: false,
                } => json!({ "kind": "direct" }),
                HostProxyRoute::Direct {
                    no_proxy_matched: true,
                } => json!({ "kind": "direct", "noProxyMatched": true }),
                HostProxyRoute::Proxy { proxy_url } => {
                    json!({ "kind": "proxy", "proxyUrl": proxy_url })
                }
                HostProxyRoute::Invalid { reason } => {
                    json!({ "kind": "invalid", "reason": reason })
                }
            };
            if answer != row["answer"] {
                different.push(number);
            }
        }
        assert!(different.is_empty(), "rows that differ: {different:?}");
    }

    /// One scripted step of a double; a gate is a token that opens when it is cancelled.
    enum Step {
        Fail,
        Wait(CancelToken),
        FailAfter(CancelToken),
    }

    type Steps = Mutex<VecDeque<Step>>;

    /// The doubles of a transport and what happened to them.
    #[derive(Default)]
    struct Script {
        events: Mutex<Vec<String>>,
        options: Steps,
        create: Steps,
        fetch: Steps,
        close: Steps,
        made: Mutex<usize>,
    }

    impl Script {
        fn event(&self, event: impl Into<String>) {
            lock(&self.events).push(event.into());
        }

        fn has(&self, event: &str) -> bool {
            lock(&self.events).iter().any(|it| it.starts_with(event))
        }

        fn next(steps: &Steps) -> Result<(), SharedError> {
            let step = lock(steps).pop_front();
            let scripted = || Err(SharedError::message("scripted"));
            match step {
                None => Ok(()),
                Some(Step::Fail) => scripted(),
                Some(Step::Wait(gate)) => {
                    assert!(gate.wait(LIMIT), "the gate stays shut");
                    Ok(())
                }
                Some(Step::FailAfter(gate)) => {
                    assert!(gate.wait(LIMIT), "the gate stays shut");
                    scripted()
                }
            }
        }
    }

    struct Double {
        id: String,
        script: Arc<Script>,
    }

    /// No response can be made without a network: a double answers an error whose text is that of
    /// the response in the original's row.
    fn answered(text: &str) -> Result<FetchResponse, HostApiNetworkError> {
        Err(SharedError::message(text).into())
    }

    impl HostDispatcher for Double {
        fn fetch(
            &self,
            request: FetchRequest,
            _cancel: &CancelToken,
        ) -> Result<FetchResponse, HostApiNetworkError> {
            self.script
                .event(format!("fetch {} {}", self.id, request.url));
            Script::next(&self.script.fetch)?;
            answered("proxied")
        }

        fn close(&self) -> Result<(), SharedError> {
            self.script.event(format!("close {}", self.id));
            Script::next(&self.script.close)?;
            self.script.event(format!("closed {}", self.id));
            Ok(())
        }

        fn destroy(&self) -> Result<(), SharedError> {
            self.script.event(format!("destroy {}", self.id));
            Script::next(&self.script.close)
        }
    }

    /// A transport over doubles.
    #[derive(Clone)]
    struct Life {
        script: Arc<Script>,
        transport: Arc<HostApiNetworkTransport>,
    }

    impl Life {
        fn new(options: HostApiNetworkOptions) -> Life {
            let script = Arc::new(Script::default());
            let (reads, makes, direct) = (script.clone(), script.clone(), script.clone());
            let create: CreateHostDispatcher = Arc::new(move |route, ca| {
                let id = {
                    let mut made = lock(&makes.made);
                    *made += 1;
                    format!("d{made}")
                };
                let (kind, proxy) = match route {
                    HostProxyRoute::Proxy { proxy_url } => ("proxy", proxy_url.as_str()),
                    HostProxyRoute::Direct { .. } => ("direct", "none"),
                    HostProxyRoute::Invalid { .. } => ("invalid", "none"),
                };
                let ca = ca.unwrap_or("none");
                makes.event(format!("create {id} {kind} {proxy} {ca}"));
                Script::next(&makes.create)?;
                let script = makes.clone();
                Ok(Arc::new(Double { id, script }) as Arc<dyn HostDispatcher>)
            });
            let transport = create_host_api_network_transport(
                Arc::new(move || {
                    reads.event("options");
                    Script::next(&reads.options)?;
                    Ok(options.clone())
                }),
                HostApiNetworkTransportDependencies {
                    create_dispatcher: Some(create),
                    fetch_direct: Some(Arc::new(move |request, _| {
                        direct.event(format!("direct {}", request.url));
                        answered("direct")
                    })),
                },
            );
            let transport = Arc::new(transport);
            Life { script, transport }
        }

        fn fetch_from(&self, path: &str, host: &str) {
            let (cancel, _timer) = limited();
            let request = FetchRequest::get(&format!("https://{host}/{path}"));
            let Err(error) = self.transport.fetch(request, &cancel) else {
                panic!("a double answers no response");
            };
            self.script.event(format!("{path}: {error}"));
        }

        fn fetch(&self, path: &str) {
            self.fetch_from(path, "api.example");
        }

        fn fetch_beside(&self, path: &'static str) -> thread::JoinHandle<()> {
            let life = self.clone();
            thread::spawn(move || life.fetch(path))
        }

        fn wait(&self, label: &str) {
            let (cancel, _timer) = limited();
            let waited = self.transport.dispose_and_wait(&cancel);
            assert!(waited.is_ok(), "{label} did not end");
            self.script.event(format!("{label} done"));
        }

        fn wait_beside(&self, label: &'static str) -> thread::JoinHandle<()> {
            let life = self.clone();
            thread::spawn(move || life.wait(label))
        }

        fn has_begun_to_dispose(&self) -> bool {
            lock(&self.transport.shared.state).disposal.is_some()
        }

        /// A gate in front of the next step of `steps`.
        fn gate(steps: &Steps, step: fn(CancelToken) -> Step) -> CancelToken {
            let gate = CancelToken::new();
            lock(steps).push_back(step(gate.clone()));
            gate
        }

        fn open(gate: &CancelToken) {
            gate.cancel(CancelReason::User);
        }
    }

    /// Two requests at once that wait for the same setup, held until both wait. The setup is held
    /// by the state, by the thread that makes it and twice by each waiter.
    fn two_beside<T>(life: &Life, gate: &CancelToken, setup: impl Fn() -> Option<Arc<Setup<T>>>) {
        let both = [life.fetch_beside("one"), life.fetch_beside("two")];
        until("two waiters", || {
            setup().is_some_and(|setup| Arc::strong_count(&setup) == 7)
        });
        Life::open(gate);
        for it in both {
            it.join().expect("a request");
        }
    }

    fn live(name: &str, life: &Life) {
        let script = &life.script;
        let transport = &life.transport;
        let state = || lock(&transport.shared.state);
        match name {
            "reuse" => {
                life.fetch("one");
                life.fetch("two");
            }
            "direct" => {
                life.fetch("one");
                transport.dispose();
                life.fetch("two");
            }
            "invalid" => {
                life.fetch("one");
                life.fetch("two");
            }
            "two-routes" => {
                life.fetch("one");
                life.fetch_from("two", "inner.example");
                life.fetch_from("three", "inner.example");
                transport.dispose();
            }
            "options-fail" => {
                let gate = Life::gate(&script.options, Step::FailAfter);
                two_beside(life, &gate, || state().options.clone());
                life.fetch("three");
            }
            "create-fail" => {
                let gate = Life::gate(&script.create, Step::FailAfter);
                two_beside(life, &gate, || {
                    let state = state();
                    let (_, entry) = state.dispatchers.first()?;
                    Some(Arc::clone(&entry.dispatcher))
                });
                life.fetch("three");
            }
            "dispose-twice" => {
                life.fetch("one");
                transport.dispose();
                transport.dispose();
                life.wait("wait");
                life.fetch("two");
            }
            "wait-then-dispose" => {
                life.fetch("one");
                life.wait("wait");
                transport.dispose();
                life.wait("again");
            }
            "dispose-unused" => {
                life.wait("wait");
                life.fetch("one");
            }
            "dispose-in-options" => {
                let gate = Life::gate(&script.options, Step::Wait);
                let one = life.fetch_beside("one");
                until("the options", || script.has("options"));
                transport.dispose();
                Life::open(&gate);
                one.join().expect("one");
            }
            "dispose-in-create" => {
                let gate = Life::gate(&script.create, Step::Wait);
                let one = life.fetch_beside("one");
                until("the dispatcher", || script.has("create"));
                transport.dispose();
                script.event("open");
                Life::open(&gate);
                one.join().expect("one");
            }
            "wait-in-create" | "wait-in-failing-create" => {
                let step = if name == "wait-in-create" {
                    Step::Wait
                } else {
                    Step::FailAfter
                };
                let gate = Life::gate(&script.create, step);
                let one = life.fetch_beside("one");
                until("the dispatcher", || script.has("create"));
                let wait = life.wait_beside("wait");
                until("the dispose", || life.has_begun_to_dispose());
                script.event("open");
                Life::open(&gate);
                one.join().expect("one");
                wait.join().expect("wait");
            }
            "wait-for-close" => {
                let gate = Life::gate(&script.close, Step::Wait);
                life.fetch("one");
                let wait = life.wait_beside("wait");
                until("the close", || script.has("close d1"));
                script.event("open");
                Life::open(&gate);
                wait.join().expect("wait");
            }
            "close-fails" => {
                lock(&script.close).push_back(Step::Fail);
                life.fetch("one");
                life.wait("wait");
            }
            _ => panic!("no script for the row {name}"),
        }
    }

    #[test]
    fn a_transport_lives_as_the_original_does() {
        let rows = rows("life");
        assert_eq!(rows.len(), 15);
        for row in rows {
            let name = text(&row["name"]).expect("name");
            let expected = texts(&row["events"]);
            let life = Life::new(options_of(&row));
            live(&name, &life);
            until(&name, || lock(&life.script.events).len() >= expected.len());
            let events = lock(&life.script.events).clone();
            // Requests that end beside something else have no order against it: their lines are
            // compared as a set, all others in their order.
            let beside = [
                "options-fail",
                "create-fail",
                "dispose-in-create",
                "wait-in-create",
                "wait-in-failing-create",
            ];
            if beside.contains(&name.as_str()) {
                let ordered = |events: &[String]| -> Vec<String> {
                    let request = |it: &str| it.starts_with("one: ") || it.starts_with("two: ");
                    events.iter().filter(|it| !request(it)).cloned().collect()
                };
                assert_eq!(ordered(&events), ordered(&expected), "{name}");
                assert_eq!(sorted(events), sorted(expected), "{name}");
            } else {
                assert_eq!(events, expected, "{name}");
            }
            if life.has_begun_to_dispose() {
                let left = lock(&life.transport.shared.state).dispatchers.len();
                assert_eq!(left, 0, "{name}: nothing stays in the map");
            }
        }
    }

    #[test]
    fn a_request_is_counted_before_a_dispose_or_refused_by_it() {
        let options = || HostApiNetworkOptions {
            http_proxy: Some("http://proxy.example:8080".to_owned()),
            ..HostApiNetworkOptions::default()
        };
        // The request first: the wait does not end, and nothing is closed, before it has ended.
        let life = Life::new(options());
        let gate = Life::gate(&life.script.fetch, Step::Wait);
        let one = life.fetch_beside("one");
        until("the request", || life.script.has("fetch d1"));
        let wait = life.wait_beside("wait");
        until("the dispose", || life.has_begun_to_dispose());
        thread::sleep(Duration::from_millis(50));
        assert!(!life.script.has("close d1"), "closed under a request");
        assert!(!life.script.has("wait done"), "ended before the request");
        Life::open(&gate);
        one.join().expect("one");
        wait.join().expect("wait");
        assert!(life.script.has("one: proxied"));
        assert!(life.script.has("closed d1"));

        // The dispose first: the request is refused and reaches no dispatcher.
        let life = Life::new(options());
        let gate = Life::gate(&life.script.create, Step::Wait);
        let one = life.fetch_beside("one");
        until("the dispatcher", || life.script.has("create d1"));
        life.transport.dispose();
        Life::open(&gate);
        one.join().expect("one");
        assert!(life.script.has(&format!("one: {}", disposed())));
        assert!(!life.script.has("fetch"), "a refused request was sent");
    }

    /// A listener on 127.0.0.1. `seen` holds the first line of each connection, or `tls`.
    struct Served {
        port: u16,
        seen: Arc<Mutex<Vec<String>>>,
        stop: CancelToken,
    }

    impl Drop for Served {
        fn drop(&mut self) {
            self.stop.cancel(CancelReason::Shutdown);
        }
    }

    impl Served {
        fn url(&self, scheme: &str) -> String {
            format!("{scheme}://127.0.0.1:{}/", self.port)
        }

        fn seen(&self) -> Vec<String> {
            lock(&self.seen).clone()
        }
    }

    fn first_line(socket: &mut TcpStream) -> String {
        socket.set_nonblocking(false).expect("a blocking socket");
        socket.set_read_timeout(Some(LIMIT)).expect("a limit");
        let mut head = Vec::new();
        let mut chunk = [0u8; 4096];
        while !head.ends_with(b"\r\n\r\n") {
            let count = socket.read(&mut chunk).expect("a request");
            head.extend_from_slice(&chunk[..count]);
            if head.first() == Some(&0x16) {
                return "tls".to_owned();
            }
            assert!(count > 0, "the request ended early");
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        head.lines().next().unwrap_or_default().to_owned()
    }

    fn serve(answer: impl Fn(&mut TcpStream, &str) + Send + 'static) -> Served {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("address").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = CancelToken::new();
        let (lines, stopped) = (Arc::clone(&seen), stop.clone());
        thread::spawn(move || {
            let end = Instant::now() + LIMIT;
            while !stopped.is_cancelled() && Instant::now() < end {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let line = first_line(&mut socket);
                        lock(&lines).push(line.clone());
                        answer(&mut socket, &line);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(1)),
                }
            }
        });
        Served { port, seen, stop }
    }

    fn send(socket: &mut TcpStream, text: &str) {
        // A client that gave up has closed the connection: no fault of the test.
        let _ = socket.write_all(text.as_bytes());
    }

    fn over_the_network(options: HostApiNetworkOptions) -> HostApiNetworkTransport {
        create_host_api_network_transport(
            Arc::new(move || Ok(options.clone())),
            HostApiNetworkTransportDependencies::default(),
        )
    }

    fn with_ca(file: &str) -> HostApiNetworkOptions {
        HostApiNetworkOptions {
            ca_cert_path: Some(format!("{CA_FILES}{file}")),
            ..HostApiNetworkOptions::default()
        }
    }

    fn get(url: &str) -> FetchRequest {
        let mut request = FetchRequest::get(url);
        request.timeout = Some(LIMIT);
        request
    }

    #[test]
    fn a_proxy_gets_a_tunnel_for_https_and_the_whole_address_for_http() {
        let rows = rows("first-line");
        assert_eq!(rows.len(), 4);
        for row in rows {
            let name = text(&row["name"]).expect("name");
            let refuses = row["proxied"] == "refuses";
            let proxy = serve(move |socket, _| {
                if refuses {
                    send(
                        socket,
                        "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n",
                    );
                }
            });
            let transport = over_the_network(HostApiNetworkOptions {
                http_proxy: Some(format!("http://127.0.0.1:{}", proxy.port)),
                ..HostApiNetworkOptions::default()
            });
            let url = text(&row["url"]).expect("url");
            let (cancel, _timer) = limited();
            let answer = transport.fetch(get(&url), &cancel);
            // RECORDED DEVIATIONS: no tunnel for http, so that a refusal is a response; and a
            // proxy that closes is dialled once, where the row says `again`.
            let (seen, answers) = if name == "http" {
                let seen = "GET http://target.example:8080/path?x=1 HTTP/1.1".to_owned();
                (vec![seen], refuses)
            } else {
                (texts(&row["seen"]), false)
            };
            assert_eq!(proxy.seen(), seen, "{name}, refuses: {refuses}");
            assert_eq!(answer.is_ok(), answers, "{name}, refuses: {refuses}");
            assert_eq!(row["again"], !refuses, "{name}");
            if let Ok(response) = answer {
                assert_eq!(response.status, 502, "{name}");
            }
        }
    }

    #[test]
    fn a_ca_file_without_a_usable_certificate_is_no_ca_and_a_missing_one_is_an_error() {
        let rows = rows("ca");
        assert_eq!(rows.len(), 8);
        for row in rows {
            let file = text(&row["file"]).expect("file");
            let scheme = text(&row["scheme"]).expect("scheme");
            let server = serve(|socket, line| {
                if line != "tls" {
                    send(socket, "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok");
                }
            });
            let transport = over_the_network(with_ca(&file));
            let (cancel, _timer) = limited();
            let answer = transport
                .fetch(get(&server.url(&scheme)), &cancel)
                .and_then(|response| Ok(response.text()?));
            assert_eq!(server.seen(), texts(&row["seen"]), "{file} {scheme}");
            let errors = &row["answer"]["error"];
            match answer {
                Ok(body) => assert_eq!(row["answer"]["ok"], body, "{file} {scheme}"),
                Err(HostApiNetworkError::Shared(error)) => {
                    let message = error.to_string().replace(CA_FILES, "");
                    assert_eq!(errors[0]["message"], message, "{file} {scheme}");
                }
                Err(HostApiNetworkError::Net(error)) => {
                    // The network layer does not name the phase of a connection that ends in the
                    // TLS handshake: a debt of that crate, named in this file's header.
                    assert_eq!(errors[1]["code"], "ECONNRESET", "{file} {scheme}");
                    assert_eq!(error.code(), "UND_ERR_SOCKET", "{file} {scheme}");
                }
            }
            assert!(transport.dispose_and_wait(&cancel).is_ok());
        }
    }

    const HEAD: &str = "HTTP/1.1 200 OK\r\ncontent-length: 6\r\n\r\n";

    /// A server that keeps back the head, the rest of the body, or nothing, until `gate` opens.
    fn holding(held: &str, gate: &CancelToken) -> Served {
        let whole = format!("{HEAD}abcdef");
        let now = match held {
            "head" => 0,
            "body" => whole.len() - 3,
            _ => whole.len(),
        };
        let gate = gate.clone();
        serve(move |socket, _| {
            send(socket, &whole[..now]);
            gate.wait(LIMIT);
            send(socket, &whole[now..]);
        })
    }

    #[test]
    fn a_dispose_ends_or_awaits_what_is_on_the_wire() {
        const REST: &str = "the server sends the rest";
        let rows = rows("wire");
        assert_eq!(rows.len(), 12);
        for row in rows {
            let field = |name: &str| text(&row[name]).expect("a field");
            let (through, held, mode) = (field("through"), field("held"), field("mode"));
            let name = format!("{through} {held} {mode}");
            if name == "dispatcher nothing disposeAndWait" {
                // Its own test: a_whole_body_that_nobody_reads_holds_up_a_wait.
                continue;
            }
            let gate = CancelToken::new();
            let server = holding(&held, &gate);
            let transport = Arc::new(over_the_network(if through == "dispatcher" {
                with_ca("text.pem")
            } else {
                HostApiNetworkOptions::default()
            }));
            let events = Arc::new(Mutex::new(Vec::<String>::new()));
            let arrived = CancelToken::new();
            let request = {
                let (transport, events) = (Arc::clone(&transport), Arc::clone(&events));
                let (arrived, url) = (arrived.clone(), server.url("http"));
                let unread = held == "nothing";
                thread::spawn(move || {
                    let (cancel, _timer) = limited();
                    let mut kept = None;
                    let answer = transport.fetch(get(&url), &cancel).and_then(|response| {
                        arrived.cancel(CancelReason::User);
                        if unread {
                            kept = Some(response);
                            return Ok("not read".to_owned());
                        }
                        Ok(response.text()?)
                    });
                    let ended = if answer.is_ok() { "done" } else { "failed" };
                    lock(&events).push(format!("request {ended}"));
                    (answer, kept)
                })
            };
            if held == "head" {
                until("the request", || server.seen().len() == 1);
            } else {
                assert!(arrived.wait(LIMIT), "{name}: no head");
            }
            let wait = if mode == "dispose" {
                transport.dispose();
                None
            } else {
                let (transport, events) = (Arc::clone(&transport), Arc::clone(&events));
                Some(thread::spawn(move || {
                    let (cancel, _timer) = limited();
                    let waited = transport.dispose_and_wait(&cancel);
                    assert!(waited.is_ok(), "the wait did not end");
                    lock(&events).push("wait done".to_owned());
                }))
            };
            let expected = texts(&row["events"]);
            let before = expected
                .iter()
                .position(|it| it == REST)
                .expect("the rest is sent");
            until(&name, || lock(&events).len() >= before);
            thread::sleep(Duration::from_millis(50));
            let first = std::mem::take(&mut *lock(&events));
            gate.cancel(CancelReason::User);
            let (answer, kept) = request.join().expect("the request");
            if let Some(wait) = wait {
                wait.join().expect("the wait");
            }
            drop(kept);
            let then = lock(&events).clone();
            // Two threads end beside each other: each half is compared as a set.
            assert_eq!(sorted(first), sorted(expected[..before].to_vec()), "{name}");
            assert_eq!(
                sorted(then),
                sorted(expected[before + 1..].to_vec()),
                "{name}: after the rest"
            );
            match answer {
                Ok(body) => assert_eq!(row["answer"]["ok"], body, "{name}"),
                Err(error) => {
                    // RECORDED DEVIATION: a cancellation where undici says "destroyed".
                    assert!(error.is_cancelled(), "{name}");
                    let code = &row["answer"]["error"][1]["code"];
                    assert_eq!(code, "UND_ERR_DESTROYED", "{name}");
                }
            }
        }
    }

    #[test]
    fn a_whole_body_that_nobody_reads_holds_up_a_wait() {
        let gate = CancelToken::new();
        let server = holding("nothing", &gate);
        let transport = over_the_network(with_ca("text.pem"));
        let (cancel, _timer) = limited();
        let response = transport
            .fetch(get(&server.url("http")), &cancel)
            .expect("the head arrives");
        // RECORDED DEVIATION: the original's wait ends here.
        let (short, _short_timer) =
            CancelToken::new().with_deadline(&SystemClock::new(), Duration::from_millis(100));
        let waited = transport.dispose_and_wait(&short);
        assert!(waited.is_err_and(|error| error.is_cancelled()));
        drop(response);
        assert!(transport.dispose_and_wait(&cancel).is_ok());
        gate.cancel(CancelReason::User);
    }

    /// Hands the response of a transport on as it is, as the host's API client does.
    struct HandsOn(HostApiNetworkTransport);

    impl ApiClient for HandsOn {
        fn request(
            &self,
            input: &str,
            _init: ApiRequestInit,
            cancel: &CancelToken,
        ) -> Result<FetchResponse, SharedError> {
            let answer = self.0.fetch(get(input), cancel);
            answer.map_err(|error| SharedError::message(error.to_string()))
        }
    }

    #[test]
    fn a_held_body_that_was_handed_on_is_ended_by_dispose_and_awaited_by_a_wait() {
        for ends in ["dispose", "the server"] {
            let gate = CancelToken::new();
            let server = holding("body", &gate);
            let client = Arc::new(HandsOn(over_the_network(with_ca("text.pem"))));
            let (cancel, _timer) = limited();
            let response = client
                .request(&server.url("http"), ApiRequestInit::default(), &cancel)
                .expect("the head arrives");
            let mut stream = response.into_stream();
            let first = stream.next(&cancel).expect("a read").expect("a part");
            assert_eq!(first, b"abc", "{ends}");
            let reader = thread::spawn(move || {
                let (cancel, _timer) = limited();
                let next = stream.next(&cancel);
                // The stream stays open until the reader has said what it got.
                (next, stream.is_finished())
            });
            let waited = if ends == "dispose" {
                thread::sleep(Duration::from_millis(50));
                assert!(!reader.is_finished(), "the body is not held");
                client.0.dispose();
                None
            } else {
                let client = Arc::clone(&client);
                let wait = thread::spawn(move || {
                    let (cancel, _timer) = limited();
                    client.0.dispose_and_wait(&cancel).is_ok()
                });
                thread::sleep(Duration::from_millis(50));
                assert!(!wait.is_finished(), "the wait ended before the body");
                gate.cancel(CancelReason::User);
                Some(wait)
            };
            let (next, finished) = reader.join().expect("the reader");
            assert!(finished, "{ends}: the body has ended");
            match waited {
                None => {
                    let error = next.expect_err("the read is ended");
                    assert!(error.is_cancelled(), "{error}");
                    assert!(!gate.is_cancelled(), "the server still holds the rest");
                }
                Some(wait) => {
                    assert_eq!(next.expect("a read").as_deref(), Some(&b"def"[..]));
                    assert!(wait.join().expect("the wait"), "the wait ended");
                }
            }
            assert!(client.0.dispose_and_wait(&cancel).is_ok(), "{ends}");
            gate.cancel(CancelReason::User);
        }
    }
}
