//! `Client`: the blocking HTTP/1.1 client of the port, the replacement for `fetch`.
//!
//! The port has no TypeScript file for this. It replaces Node's `fetch` (undici), the
//! `http`/`https` requests of `adapters/src/network/proxy-fetch.ts` and the transport of the
//! Vercel AI SDK. Differences that matter to callers:
//!
//! - Blocking calls with a [`CancelToken`]: cancelling it makes a blocked connect, handshake,
//!   write or read return within milliseconds with `NetError::Cancelled`; the token stays in
//!   force while the response body is read.
//! - Three timeouts, all measured on the [`Clock`] of the options: `connect_timeout` (name
//!   resolution, TCP, proxy tunnel and TLS handshake together), `idle_timeout` (no progress of a
//!   blocking read or write, reported as `Timeout(Headers)` or `Timeout(Body)`: the port of the
//!   model stream idle timeout of `stream-idle-timeout.ts`) and `total_timeout` (the whole
//!   request, body included). The connection attempt delay between addresses (250 ms) is real
//!   time, not clock time.
//! - Keep-alive pool per origin and proxy. A reused connection that fails before one response
//!   byte arrived is retried once on a fresh connection (the server closed it while it idled).
//! - Redirects are followed only when `Request::redirect` says so (`fetch` follows by default,
//!   but the TypeScript callers that matter use `redirect: "manual"` and resolve `Location`
//!   themselves). Credentials in the URL are rejected, as `fetch` does; the refusal names the
//!   address through [`Url::href_for_message`], where the original's text names all of it (a
//!   RECORDED DEVIATION: no error text carries a password or a token). "The URL has no host" is
//!   tested with an address the parser never gives; "the URL has no port" is unplayed, because
//!   every scheme that gets there has a default port.
//! - Responses with a `Content-Encoding` other than `identity` are not decoded (see `Body`).
//! - `101 Switching Protocols` is returned as a response; [`Response::into_upgraded`] hands out
//!   the connection (WebSocket).
//!
//! Proxies come from `crate::proxy`: [`ProxyConfig::decide`] chooses the route; a tunnelled
//! route runs `ProxyEndpoint::tunnel` on the connected (and for `https://` proxies TLS-wrapped)
//! stream, a plain `http` target through an HTTP proxy gets an absolute-form request line and
//! `Proxy-Authorization`. A WebSocket handshake (`ws:`/`wss:` URL or `Upgrade: websocket`) is
//! always tunnelled, as `proxy-agent` does: a proxy does not forward an upgrade in absolute form.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use zc_rt::poll::{Interest, Waker, poll_fds};
use zc_rt::{CancelToken, Clock, Scheduled, SystemClock};

use crate::body::{Body, LiveParts, Release};
use crate::dns;
use crate::error::{NetError, NetResult, Phase};
use crate::headers::Headers;
use crate::http1::{
    Conn, Ctl, Framing, Io, Limits, ResponseHead, Upgraded, encode_request, framing, keep_alive,
    read_response_head, unsupported_coding,
};
use crate::proxy::{ProxyConfig, ProxyDecision, ProxyEndpoint};
use crate::tls::TlsConfig;
use crate::url::Url;

/// Delay between connection attempts to successive addresses (RFC 8305 "Connection Attempt Delay").
const CONNECT_ATTEMPT_DELAY: Duration = Duration::from_millis(250);

/// Largest redirect body that is read to keep the connection for reuse.
const REDIRECT_DRAIN_LIMIT: usize = 64 * 1024;

/// How a request treats redirect responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Redirect {
    /// Return the redirect response itself (`redirect: "manual"`).
    #[default]
    Manual,
    /// Follow up to `max` redirects (`redirect: "follow"`).
    Follow {
        /// The most redirects followed before the request fails with `TooManyRedirects`.
        max: u8,
    },
}

/// Settings of a [`Client`].
#[derive(Clone)]
pub struct ClientOptions {
    /// Name resolution, TCP connect, proxy tunnel and TLS handshake together; `None` disables.
    pub connect_timeout: Option<Duration>,
    /// No progress of a blocking read or write for this long; `None` disables.
    pub idle_timeout: Option<Duration>,
    /// The whole request including the body; `None` disables.
    pub total_timeout: Option<Duration>,
    /// The proxy policy (`None` connects directly).
    pub proxy: Option<ProxyConfig>,
    /// The TLS configuration (`None` trusts the bundled roots, built on first use).
    pub tls: Option<TlsConfig>,
    /// The `User-Agent` header sent when a request has none.
    pub user_agent: Option<String>,
    /// The clock of every timeout.
    pub clock: Arc<dyn Clock>,
    /// Idle connections kept per origin.
    pub max_idle_per_host: usize,
    /// How long an idle connection stays in the pool.
    pub idle_ttl: Duration,
    /// Parser limits.
    pub limits: Limits,
}

impl Default for ClientOptions {
    /// The defaults of undici's `fetch`: 10 s to connect, 300 s without progress, no total limit.
    fn default() -> Self {
        ClientOptions {
            connect_timeout: Some(Duration::from_secs(10)),
            idle_timeout: Some(Duration::from_secs(300)),
            total_timeout: None,
            proxy: None,
            tls: None,
            user_agent: None,
            clock: Arc::new(SystemClock::new()),
            max_idle_per_host: 8,
            idle_ttl: Duration::from_secs(30),
            limits: Limits::default(),
        }
    }
}

impl fmt::Debug for ClientOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientOptions")
            .field("connect_timeout", &self.connect_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("total_timeout", &self.total_timeout)
            .field(
                "proxy_configured",
                &self.proxy.as_ref().is_some_and(ProxyConfig::is_configured),
            )
            .field("user_agent", &self.user_agent)
            .field("max_idle_per_host", &self.max_idle_per_host)
            .field("idle_ttl", &self.idle_ttl)
            .finish_non_exhaustive()
    }
}

/// One request. The timeouts override the options of the client for this request; `None` keeps
/// the client's value and `Some(Duration::ZERO)` disables the timeout.
#[derive(Clone)]
pub struct Request {
    /// The method, as written (`GET`, `POST`); compared case-insensitively.
    pub method: String,
    /// The target URL (`http`, `https`, `ws` or `wss`).
    pub url: Url,
    /// The request headers; `Host`, `Accept-Encoding: identity`, `User-Agent` and `Content-Length`
    /// are added when absent.
    pub headers: Headers,
    /// The request body.
    pub body: Vec<u8>,
    /// What to do with redirect responses.
    pub redirect: Redirect,
    /// Override of `ClientOptions::connect_timeout`.
    pub connect_timeout: Option<Duration>,
    /// Override of `ClientOptions::idle_timeout`.
    pub idle_timeout: Option<Duration>,
    /// Override of `ClientOptions::total_timeout`.
    pub total_timeout: Option<Duration>,
}

/// The body by its length: a token request carries its secret there.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &self.headers)
            .field("body", &format_args!("{} bytes", self.body.len()))
            .field("redirect", &self.redirect)
            .field("connect_timeout", &self.connect_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("total_timeout", &self.total_timeout)
            .finish()
    }
}

impl Request {
    /// A request with no headers and no body.
    pub fn new(method: &str, url: Url) -> Request {
        Request {
            method: method.to_string(),
            url,
            headers: Headers::new(),
            body: Vec::new(),
            redirect: Redirect::Manual,
            connect_timeout: None,
            idle_timeout: None,
            total_timeout: None,
        }
    }

    /// A `GET` request.
    pub fn get(url: Url) -> Request {
        Request::new("GET", url)
    }

    /// A `POST` request with a body.
    pub fn post(url: Url, body: Vec<u8>) -> Request {
        Request::new("POST", url).with_body(body)
    }

    /// Adds a header and returns the request.
    pub fn header(mut self, name: &str, value: &str) -> Request {
        self.headers.append(name, value);
        self
    }

    /// Sets the body and returns the request.
    pub fn with_body(mut self, body: Vec<u8>) -> Request {
        self.body = body;
        self
    }

    /// Sets the redirect policy and returns the request.
    pub fn with_redirect(mut self, redirect: Redirect) -> Request {
        self.redirect = redirect;
        self
    }
}

/// A response: status, headers and a streaming body.
#[derive(Debug)]
pub struct Response {
    /// The status code.
    pub status: u16,
    /// The reason phrase sent by the server (may be empty).
    pub status_text: String,
    /// The response headers.
    pub headers: Headers,
    /// The URL that answered (differs from the request URL after redirects).
    pub url: Url,
    /// True when at least one redirect was followed.
    pub redirected: bool,
    /// The body, still streaming from the connection.
    pub body: Body,
    upgrade: Option<Upgraded>,
}

impl Response {
    /// True for a status in 200..=299.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The response itself, or `NetError::Status` for a 4xx or 5xx status.
    pub fn error_for_status(self) -> NetResult<Response> {
        if self.status >= 400 {
            return Err(NetError::Status {
                status: self.status,
                status_text: self.status_text,
            });
        }
        Ok(self)
    }

    /// Reads the whole body (at most `limit` bytes).
    pub fn bytes(mut self, limit: usize) -> NetResult<Vec<u8>> {
        self.body.read_to_end(limit)
    }

    /// Reads the whole body (at most `limit` bytes) as UTF-8 text; invalid sequences become
    /// U+FFFD and a leading byte order mark is dropped, as `Response.text()` does.
    pub fn text(self, limit: usize) -> NetResult<String> {
        let bytes = self.bytes(limit)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// The connection of a `101 Switching Protocols` response; `Err` for any other status.
    pub fn into_upgraded(self) -> NetResult<Upgraded> {
        match self.upgrade {
            Some(upgraded) => Ok(upgraded),
            None => Err(NetError::Protocol(format!(
                "the response has status {}, not 101 Switching Protocols",
                self.status
            ))),
        }
    }
}

// ---- the connection pool ----

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PoolKey {
    secure: bool,
    host: String,
    port: u16,
    via: Option<String>,
    /// A `CONNECT` tunnel to the origin (never shared with absolute-form proxy connections).
    tunnel: bool,
}

struct IdleConn {
    conn: Conn,
    since_ms: u64,
}

struct Pool {
    idle: Mutex<HashMap<PoolKey, Vec<IdleConn>>>,
    max_per_host: usize,
    ttl_ms: u64,
    clock: Arc<dyn Clock>,
}

impl Pool {
    fn lock(&self) -> MutexGuard<'_, HashMap<PoolKey, Vec<IdleConn>>> {
        self.idle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The most recently used connection of the key that is still usable.
    fn take(&self, key: &PoolKey) -> Option<Conn> {
        let now = self.clock.now_ms();
        loop {
            let candidate = {
                let mut idle = self.lock();
                let list = idle.get_mut(key)?;
                let candidate = list.pop();
                if list.is_empty() {
                    idle.remove(key);
                }
                candidate?
            };
            let fresh = now.saturating_sub(candidate.since_ms) <= self.ttl_ms;
            if fresh && candidate.conn.looks_alive() {
                return Some(candidate.conn);
            }
        }
    }

    fn put(&self, key: PoolKey, conn: Conn) {
        if self.max_per_host == 0 {
            return;
        }
        let since_ms = self.clock.now_ms();
        let mut idle = self.lock();
        let list = idle.entry(key).or_default();
        list.push(IdleConn { conn, since_ms });
        if list.len() > self.max_per_host {
            list.remove(0);
        }
    }

    fn clear(&self) {
        self.lock().clear();
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        self.lock().values().map(Vec::len).sum()
    }
}

// ---- routes ----

struct Route {
    key: PoolKey,
    proxy: Option<ProxyEndpoint>,
    absolute_form: bool,
    /// Open a tunnel through the proxy (`ProxyEndpoint::tunnel`) before talking to the origin.
    tunnel: bool,
    host: String,
    port: u16,
    secure: bool,
}

struct Prepared {
    method: String,
    wire: Vec<u8>,
}

struct Outcome {
    head: ResponseHead,
    conn: Conn,
    key: PoolKey,
    force_close: bool,
    url: Url,
    method: String,
    redirected: bool,
}

struct ClientInner {
    options: ClientOptions,
    pool: Arc<Pool>,
    default_tls: OnceLock<TlsConfig>,
}

/// The HTTP client; cloning gives another handle to the same pool.
#[derive(Clone)]
pub struct Client {
    inner: Arc<ClientInner>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("options", &self.inner.options)
            .finish()
    }
}

fn effective(over: Option<Duration>, default: Option<Duration>) -> Option<Duration> {
    match over {
        Some(duration) if duration.is_zero() => None,
        Some(duration) => Some(duration),
        None => default,
    }
}

fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// The method, body and header changes of a followed redirect (the "HTTP-redirect fetch" of the
/// WHATWG fetch standard): a 303 (and a 301 or 302 after `POST`) turns the request into a `GET`
/// without a body; `Host` is recomputed; credentials never cross to another origin.
fn apply_redirect(
    status: u16,
    method: &mut String,
    body: &mut Vec<u8>,
    headers: &mut Headers,
    from: &Url,
    to: &Url,
) {
    let becomes_get =
        (status == 303 && method != "HEAD") || (matches!(status, 301 | 302) && method == "POST");
    if becomes_get {
        *method = "GET".to_string();
        body.clear();
        for name in [
            "content-type",
            "content-length",
            "content-encoding",
            "content-language",
            "content-location",
        ] {
            headers.remove(name);
        }
    }
    headers.remove("host");
    if from.origin() != to.origin() {
        for name in ["authorization", "cookie", "proxy-authorization"] {
            headers.remove(name);
        }
    }
}

impl Client {
    /// Builds a client.
    pub fn new(options: ClientOptions) -> Client {
        let pool = Arc::new(Pool {
            idle: Mutex::new(HashMap::new()),
            max_per_host: options.max_idle_per_host,
            ttl_ms: u64::try_from(options.idle_ttl.as_millis()).unwrap_or(u64::MAX),
            clock: options.clock.clone(),
        });
        Client {
            inner: Arc::new(ClientInner {
                options,
                pool,
                default_tls: OnceLock::new(),
            }),
        }
    }

    /// The options the client was built with.
    pub fn options(&self) -> &ClientOptions {
        &self.inner.options
    }

    /// Closes every idle pooled connection.
    pub fn close_idle(&self) {
        self.inner.pool.clear();
    }

    /// Sends a request and returns the response as soon as its head has arrived; the body
    /// streams. `cancel` governs the whole exchange including the body.
    pub fn send(&self, request: Request, cancel: &CancelToken) -> NetResult<Response> {
        cancel.check()?;
        let options = &self.inner.options;
        let idle = effective(request.idle_timeout, options.idle_timeout);
        let total = effective(request.total_timeout, options.total_timeout);
        let connect = effective(request.connect_timeout, options.connect_timeout);
        let ctl = Ctl::new(options.clock.clone(), idle);
        let link = ctl.link(cancel);
        let mut timers: Vec<Scheduled> = Vec::new();
        if let Some(total) = total {
            timers.push(ctl.schedule_trip(total, Some(Phase::Total)));
        }
        match self.run(request, &ctl, connect) {
            Ok(outcome) => self.build_response(outcome, ctl, link, timers),
            Err(err) => {
                ctl.finish();
                Err(ctl.reclassify(err))
            }
        }
    }

    fn tls(&self) -> NetResult<&TlsConfig> {
        if let Some(config) = self.inner.options.tls.as_ref() {
            return Ok(config);
        }
        if let Some(config) = self.inner.default_tls.get() {
            return Ok(config);
        }
        let built = TlsConfig::new(None)?;
        Ok(self.inner.default_tls.get_or_init(|| built))
    }

    /// Where and how a request goes. `upgrade` is the `Upgrade` request header: like
    /// `proxy-agent`, a WebSocket handshake (`ws:`/`wss:` URL or `Upgrade: websocket`) goes
    /// through an HTTP proxy in a `CONNECT` tunnel, because a proxy does not forward an upgrade
    /// sent in absolute form.
    fn route(&self, url: &Url, upgrade: Option<&str>) -> NetResult<Route> {
        if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") {
            return Err(NetError::Unsupported(format!(
                "unsupported URL protocol {:?}; only http, https, ws and wss can be requested",
                format!("{}:", url.scheme())
            )));
        }
        // RECORDED DEVIATION: the text of the original's `fetch` names the whole address; this one
        // names it without user name, password and the content of the query, because no error text
        // may carry a password, a key or a token.
        let refused =
            |why: &str| NetError::InvalidUrl(format!("{}: {why}", url.href_for_message()));
        if !url.username().is_empty() || !url.password().is_empty() {
            return Err(refused(
                "a request cannot be made to a URL that includes credentials",
            ));
        }
        let host = url
            .host_bare()
            .filter(|host| !host.is_empty())
            .ok_or_else(|| refused("the URL has no host"))?
            .to_string();
        let port = url
            .port_or_default()
            .ok_or_else(|| refused("the URL has no port"))?;
        let secure = url.is_secure();
        let decision = match &self.inner.options.proxy {
            Some(config) => config.decide(url.scheme(), &host, url.port())?,
            None => ProxyDecision::Direct {
                no_proxy_matched: false,
            },
        };
        let (proxy, via) = match decision {
            ProxyDecision::Direct { .. } => (None, None),
            ProxyDecision::Proxy { endpoint, .. } => (
                Some(endpoint.clone()),
                Some(format!(
                    "{}://{}:{}",
                    endpoint.scheme.name(),
                    endpoint.host,
                    endpoint.port
                )),
            ),
        };
        let websocket = matches!(url.scheme(), "ws" | "wss") || upgrade == Some("websocket");
        let tunnel = proxy
            .as_ref()
            .is_some_and(|endpoint| endpoint.needs_tunnel(secure || websocket));
        let absolute_form = proxy.is_some() && !tunnel;
        Ok(Route {
            key: PoolKey {
                secure,
                host: host.clone(),
                port,
                via,
                tunnel,
            },
            proxy,
            absolute_form,
            tunnel,
            host,
            port,
            secure,
        })
    }

    fn prepare(
        &self,
        method: &str,
        url: &Url,
        headers: &Headers,
        body: &[u8],
        route: &Route,
    ) -> NetResult<Prepared> {
        let mut headers = headers.clone();
        headers.set_if_absent("Host", url.host());
        headers.set_if_absent("Accept-Encoding", "identity");
        if let Some(agent) = &self.inner.options.user_agent {
            headers.set_if_absent("User-Agent", agent.as_str());
        }
        if route.absolute_form
            && let Some(authorization) = route.proxy.as_ref().and_then(ProxyEndpoint::authorization)
        {
            headers.set_if_absent("Proxy-Authorization", authorization);
        }
        let target = if route.absolute_form {
            url.without_fragment()
        } else {
            url.path_and_query()
        };
        let wire = encode_request(method, &target, &headers, body)?;
        Ok(Prepared {
            method: method.to_string(),
            wire,
        })
    }

    /// Sends the request and follows redirects as asked; returns the final head and connection.
    fn run(
        &self,
        request: Request,
        ctl: &Arc<Ctl>,
        connect: Option<Duration>,
    ) -> NetResult<Outcome> {
        let Request {
            method,
            mut url,
            mut headers,
            mut body,
            redirect,
            ..
        } = request;
        let mut method = method.to_ascii_uppercase();
        let mut redirects: u8 = 0;
        loop {
            ctl.check()?;
            let route = self.route(&url, headers.get("upgrade"))?;
            let prepared = self.prepare(&method, &url, &headers, &body, &route)?;
            let (head, conn, force_close) = self.attempt(&prepared, &route, ctl, connect)?;
            let followed = match (redirect, head.headers.get("location")) {
                (Redirect::Follow { max }, Some(location)) if is_redirect_status(head.status) => {
                    Some((max, location.to_string()))
                }
                _ => None,
            };
            let Some((max, location)) = followed else {
                return Ok(Outcome {
                    head,
                    conn,
                    key: route.key,
                    force_close,
                    redirected: redirects > 0,
                    url,
                    method: prepared.method,
                });
            };
            redirects += 1;
            if redirects > max {
                return Err(NetError::TooManyRedirects { limit: max });
            }
            let status = head.status;
            self.discard_redirect_body(&prepared.method, head, conn, &route.key, force_close, ctl);
            let next = url.join(&location)?;
            if !matches!(next.scheme(), "http" | "https" | "ws" | "wss") {
                return Err(NetError::Unsupported(format!(
                    "a redirect to {}: is not followed",
                    next.scheme()
                )));
            }
            apply_redirect(status, &mut method, &mut body, &mut headers, &url, &next);
            url = next;
        }
    }

    fn discard_redirect_body(
        &self,
        method: &str,
        head: ResponseHead,
        conn: Conn,
        key: &PoolKey,
        force_close: bool,
        ctl: &Arc<Ctl>,
    ) {
        let framing = match framing(method, &head) {
            Ok(framing) => framing,
            Err(_) => return,
        };
        let reusable = keep_alive(&head) && !force_close && framing != Framing::UntilClose;
        let pool = self.inner.pool.clone();
        let key = key.clone();
        let release = Release(Box::new(move |conn| pool.put(key, conn)));
        let mut body = Body::live(LiveParts {
            conn,
            framing: if framing == Framing::NoBody {
                Framing::Length(0)
            } else {
                framing
            },
            ctl: ctl.clone(),
            link: None,
            timers: Vec::new(),
            keep_alive: reusable,
            release: Some(release),
            rejected: None,
            limits: self.inner.options.limits,
        });
        // The redirect body is not wanted; reading it (when small) only keeps the connection.
        let _ = body.read_to_end(REDIRECT_DRAIN_LIMIT);
        body.abort();
    }

    /// One exchange on a pooled or fresh connection, with the stale-connection retry.
    fn attempt(
        &self,
        prepared: &Prepared,
        route: &Route,
        ctl: &Arc<Ctl>,
        connect: Option<Duration>,
    ) -> NetResult<(ResponseHead, Conn, bool)> {
        let mut retried = false;
        loop {
            let (mut conn, reused) = match self.inner.pool.take(&route.key) {
                Some(conn) => (conn, true),
                None => (self.dial(route, ctl, connect)?, false),
            };
            ctl.attach(conn.socket())?;
            conn.set_ctl(Some(ctl.clone()));
            let mark = conn.total_read();
            match self.exchange(&mut conn, prepared) {
                Ok((head, force_close)) => return Ok((head, conn, force_close)),
                Err(err) => {
                    let stale = reused
                        && !retried
                        && conn.total_read() == mark
                        && matches!(err, NetError::Io(_));
                    if stale && ctl.check().is_ok() {
                        retried = true;
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    /// Writes the request and reads the final response head. When the write fails because the
    /// server already answered (and closed), the answer is still returned.
    fn exchange(&self, conn: &mut Conn, prepared: &Prepared) -> NetResult<(ResponseHead, bool)> {
        let limits = &self.inner.options.limits;
        match conn.write_all(&prepared.wire) {
            Ok(()) => {
                conn.set_phase(Phase::Headers);
                Ok((read_response_head(conn, limits)?, false))
            }
            Err(err) => {
                if matches!(err, NetError::Io(_)) {
                    conn.set_phase(Phase::Headers);
                    if let Ok(head) = read_response_head(conn, limits) {
                        return Ok((head, true));
                    }
                }
                Err(err)
            }
        }
    }

    /// Opens a connection: resolve, race the addresses, proxy tunnel, TLS.
    fn dial(&self, route: &Route, ctl: &Arc<Ctl>, connect: Option<Duration>) -> NetResult<Conn> {
        let _deadline = connect.map(|limit| ctl.schedule_trip(limit, None));
        let result = self.dial_inner(route, ctl, connect);
        result.map_err(|err| ctl.reclassify(err))
    }

    fn dial_inner(
        &self,
        route: &Route,
        ctl: &Arc<Ctl>,
        connect: Option<Duration>,
    ) -> NetResult<Conn> {
        let lookup_limit = connect.unwrap_or(Duration::from_secs(120));
        let token = ctl.token();
        let (first_host, first_port) = match &route.proxy {
            Some(endpoint) => (endpoint.host.as_str(), endpoint.port),
            None => (route.host.as_str(), route.port),
        };
        ctl.set_phase(Phase::Dns);
        let addrs = dns::resolve(first_host, first_port, &token, lookup_limit)?;
        ctl.set_phase(Phase::Connect);
        let tcp = connect_race(&addrs, ctl, first_host, first_port)?;
        ctl.attach(&tcp)?;
        // An ended connection says where it was met and who was dialed (`NetError::met`).
        let peer = format!("{first_host}:{first_port}");
        let in_tls = |err: NetError| err.met_at(Phase::Tls, &peer);
        let mut stream: Box<dyn Io> = Box::new(crate::error::PeerStream::new(tcp, peer.clone()));
        if let Some(endpoint) = &route.proxy {
            if endpoint.is_tls() {
                ctl.set_phase(Phase::Tls);
                let secured = self.tls()?.connect(stream, &endpoint.host);
                stream = Box::new(secured.map_err(in_tls)?);
            }
            if route.tunnel {
                ctl.set_phase(Phase::Connect);
                let target_host = if endpoint.resolves_locally() {
                    let found = dns::resolve(&route.host, route.port, &token, lookup_limit)?;
                    match found.first() {
                        Some(addr) => addr.ip().to_string(),
                        None => route.host.clone(),
                    }
                } else {
                    route.host.clone()
                };
                endpoint
                    .tunnel(&mut stream, &target_host, route.port, &token)
                    .map_err(|err| err.met_at(Phase::Connect, &peer))?;
            }
        }
        if route.secure {
            ctl.set_phase(Phase::Tls);
            let secured = self.tls()?.connect(stream, &route.host);
            stream = Box::new(secured.map_err(in_tls)?);
        }
        ctl.set_phase(Phase::Headers);
        Ok(Conn::new(stream))
    }

    fn build_response(
        &self,
        outcome: Outcome,
        ctl: Arc<Ctl>,
        link: zc_rt::CancelGuard,
        timers: Vec<Scheduled>,
    ) -> NetResult<Response> {
        let Outcome {
            head,
            mut conn,
            key,
            force_close,
            url,
            method,
            redirected,
        } = outcome;
        let status = head.status;
        let build = |body: Body, upgrade: Option<Upgraded>, head: ResponseHead| Response {
            status: head.status,
            status_text: head.reason,
            headers: head.headers,
            url: url.clone(),
            redirected,
            body,
            upgrade,
        };
        if status == 101 {
            ctl.finish();
            drop(link);
            drop(timers);
            conn.set_ctl(None);
            return Ok(build(Body::empty(), Some(conn.into_upgraded()), head));
        }
        let framing = match framing(&method, &head) {
            Ok(framing) => framing,
            Err(err) => {
                ctl.finish();
                return Err(err);
            }
        };
        let reusable = keep_alive(&head) && !force_close && framing != Framing::UntilClose;
        if matches!(framing, Framing::NoBody | Framing::Length(0)) {
            ctl.finish();
            drop(link);
            drop(timers);
            conn.set_ctl(None);
            if reusable && conn.buffered().is_empty() {
                self.inner.pool.put(key, conn);
            }
            return Ok(build(Body::empty(), None, head));
        }
        let rejected = unsupported_coding(&head);
        let pool = self.inner.pool.clone();
        let release = Release(Box::new(move |conn| pool.put(key, conn)));
        let body = Body::live(LiveParts {
            conn,
            framing,
            ctl,
            link: Some(link),
            timers,
            keep_alive: reusable && rejected.is_none(),
            release: Some(release),
            rejected,
            limits: self.inner.options.limits,
        });
        Ok(build(body, None, head))
    }
}

// ---- connecting ----

enum Started {
    Connected(TcpStream),
    Pending(TcpStream),
}

/// Starts a non-blocking connect to `addr`.
fn start_connect(addr: SocketAddr) -> io::Result<Started> {
    let family = if addr.is_ipv6() {
        libc::AF_INET6
    } else {
        libc::AF_INET
    };
    // SAFETY: `socket(2)` takes plain integers and returns a new descriptor or -1.
    let fd = unsafe {
        libc::socket(
            family,
            libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a descriptor that was just created and nothing else owns it.
    let stream = TcpStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let result = match addr {
        SocketAddr::V4(v4) => {
            let raw = libc::sockaddr_in {
                sin_family: libc::AF_INET as libc::sa_family_t,
                sin_port: v4.port().to_be(),
                sin_addr: libc::in_addr {
                    s_addr: u32::from_ne_bytes(v4.ip().octets()),
                },
                sin_zero: [0; 8],
            };
            // SAFETY: `raw` is a fully initialised `sockaddr_in` and the length passed is its size.
            unsafe {
                libc::connect(
                    fd,
                    (&raw const raw).cast(),
                    size_of::<libc::sockaddr_in>() as libc::socklen_t,
                )
            }
        }
        SocketAddr::V6(v6) => {
            let raw = libc::sockaddr_in6 {
                sin6_family: libc::AF_INET6 as libc::sa_family_t,
                sin6_port: v6.port().to_be(),
                sin6_flowinfo: v6.flowinfo(),
                sin6_addr: libc::in6_addr {
                    s6_addr: v6.ip().octets(),
                },
                sin6_scope_id: v6.scope_id(),
            };
            // SAFETY: `raw` is a fully initialised `sockaddr_in6` and the length passed is its size.
            unsafe {
                libc::connect(
                    fd,
                    (&raw const raw).cast(),
                    size_of::<libc::sockaddr_in6>() as libc::socklen_t,
                )
            }
        }
    };
    if result == 0 {
        return Ok(Started::Connected(stream));
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EINPROGRESS) {
        Ok(Started::Pending(stream))
    } else {
        Err(err)
    }
}

fn ready_for_use(stream: TcpStream) -> NetResult<TcpStream> {
    stream.set_nonblocking(false)?;
    // Nagle only delays small writes that are followed by a wait; a request is one write.
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Connects to the first address that accepts: attempts start one after another, a new one when
/// the previous failed or after the attempt delay, and the first to complete wins. Returns when
/// `ctl` is stopped (the waker wakes the wait).
fn connect_race(addrs: &[SocketAddr], ctl: &Ctl, host: &str, port: u16) -> NetResult<TcpStream> {
    let waker = Arc::new(Waker::new()?);
    ctl.set_waker(Some(waker.clone()));
    let outcome = race(addrs, ctl, &waker, CONNECT_ATTEMPT_DELAY, host, port);
    ctl.set_waker(None);
    outcome
}

fn race(
    addrs: &[SocketAddr],
    ctl: &Ctl,
    waker: &Waker,
    delay: Duration,
    host: &str,
    port: u16,
) -> NetResult<TcpStream> {
    let mut pending: Vec<TcpStream> = Vec::new();
    let mut next = 0;
    let mut last_error: Option<io::Error> = None;
    let mut next_start = Instant::now();
    loop {
        ctl.check()?;
        while next < addrs.len() && (pending.is_empty() || Instant::now() >= next_start) {
            let addr = addrs[next];
            next += 1;
            match start_connect(addr) {
                Ok(Started::Connected(stream)) => return ready_for_use(stream),
                Ok(Started::Pending(stream)) => {
                    pending.push(stream);
                    next_start = Instant::now() + delay;
                }
                Err(err) => last_error = Some(err),
            }
        }
        if pending.is_empty() {
            let source = last_error.unwrap_or_else(|| io::Error::other("no address to connect to"));
            return Err(NetError::Connect {
                target: format!("{host}:{port}"),
                source,
            });
        }
        let mut fds = vec![(waker.fd(), Interest::Read)];
        fds.extend(
            pending
                .iter()
                .map(|stream| (stream.as_raw_fd(), Interest::Write)),
        );
        let timeout = if next < addrs.len() {
            Some(next_start.saturating_duration_since(Instant::now()))
        } else {
            None
        };
        let ready = poll_fds(&fds, timeout)?;
        if ready.iter().any(|entry| entry.index == 0) {
            ctl.check()?;
            waker.drain();
        }
        let mut winner = None;
        let mut failed: Vec<usize> = Vec::new();
        for entry in ready.iter().filter(|entry| entry.index > 0) {
            let slot = entry.index - 1;
            match pending[slot].take_error() {
                Ok(None) if entry.writable && !entry.error => {
                    winner = Some(slot);
                    break;
                }
                Ok(None) => failed.push(slot),
                Ok(Some(err)) | Err(err) => {
                    last_error = Some(err);
                    failed.push(slot);
                }
            }
        }
        if let Some(slot) = winner {
            return ready_for_use(pending.swap_remove(slot));
        }
        failed.sort_unstable();
        for slot in failed.into_iter().rev() {
            pending.remove(slot);
        }
        // A failed attempt makes the next address due at once.
        next_start = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http1::testutil::*;
    use crate::sse::SseStream;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use zc_rt::CancelReason;

    /// The debug text of a request holds nothing of its body: a token request carries its secret
    /// there. The failure says in which form it leaked, never the text.
    #[test]
    fn the_debug_text_of_a_request_holds_no_body() {
        const SECRET: &str = "hidden-word";
        let url = Url::parse("http://someone:hidden-word@127.0.0.1/a?key=hidden-word");
        let request = Request::post(url.expect("a url"), SECRET.as_bytes().to_vec());
        let text = format!("{request:?}");
        // A list of bytes prints as numbers.
        let numbers = format!("{:?}", SECRET.as_bytes());
        assert!(
            !text.contains(numbers.trim_matches(['[', ']'])),
            "the text holds the body as numbers"
        );
        assert!(!text.contains(SECRET), "the text holds a secret as text");
        assert!(text.contains("11 bytes"), "the text lacks the length");
    }

    fn client() -> Client {
        Client::new(ClientOptions::default())
    }

    fn quick_client(idle_ms: u64) -> Client {
        Client::new(ClientOptions {
            idle_timeout: Some(Duration::from_millis(idle_ms)),
            ..ClientOptions::default()
        })
    }

    fn never() -> CancelToken {
        CancelToken::new()
    }

    /// A server that answers every request with `body`, keeping the connection open.
    fn echo_server() -> TestServer {
        TestServer::start(|mut peer| {
            while let Some((head, body)) = peer.read_request() {
                let first_line = head.lines().next().unwrap_or("").to_string();
                let reply = format!("{first_line}|{}", String::from_utf8_lossy(&body));
                peer.send(&ok_with_length(reply.as_bytes()));
            }
        })
    }

    #[test]
    fn get_over_plain_http_to_loopback() {
        let server = TestServer::start(|mut peer| {
            let (head, _) = peer.read_request().unwrap();
            assert!(
                head.starts_with("GET /v1/models?x=1 HTTP/1.1\r\n"),
                "{head}"
            );
            assert!(head.contains("Host: 127.0.0.1:"), "{head}");
            assert!(head.contains("Accept-Encoding: identity\r\n"), "{head}");
            assert!(head.contains("User-Agent: zc-test\r\n"), "{head}");
            peer.send(&response(
                "200 OK",
                &[
                    ("Content-Type", "application/json"),
                    ("Content-Length", "7"),
                ],
                b"{\"a\":1}",
            ));
        });
        let client = Client::new(ClientOptions {
            user_agent: Some("zc-test".to_string()),
            ..ClientOptions::default()
        });
        let response = client
            .send(Request::get(server.url("/v1/models?x=1")), &never())
            .unwrap();
        assert_eq!(
            (response.status, response.status_text.as_str()),
            (200, "OK")
        );
        assert!(response.ok());
        assert_eq!(
            response.headers.get("content-type"),
            Some("application/json")
        );
        assert!(!response.redirected);
        assert_eq!(response.url.pathname(), "/v1/models");
        assert_eq!(response.text(1024).unwrap(), "{\"a\":1}");
    }

    #[test]
    fn post_sends_the_body_with_a_content_length() {
        let server = echo_server();
        let request = Request::post(server.url("/v1/messages"), b"{\"model\":\"m\"}".to_vec())
            .header("Content-Type", "application/json");
        let response = client().send(request, &never()).unwrap();
        assert_eq!(
            response.text(1024).unwrap(),
            "POST /v1/messages HTTP/1.1|{\"model\":\"m\"}"
        );
    }

    #[test]
    fn keep_alive_reuses_one_connection() {
        let server = echo_server();
        let client = client();
        for index in 0..3 {
            let response = client
                .send(Request::get(server.url(&format!("/n{index}"))), &never())
                .unwrap();
            assert_eq!(
                response.text(1024).unwrap(),
                format!("GET /n{index} HTTP/1.1|")
            );
        }
        assert_eq!(
            server.accepted(),
            1,
            "three requests must share one connection"
        );
        assert_eq!(client.inner.pool.count(), 1);
        client.close_idle();
        assert_eq!(client.inner.pool.count(), 0);
    }

    #[test]
    fn connection_close_is_not_reused() {
        let server = TestServer::start(|mut peer| {
            if peer.read_request().is_some() {
                peer.send(&response(
                    "200 OK",
                    &[("Content-Length", "2"), ("Connection", "close")],
                    b"ok",
                ));
            }
        });
        let client = client();
        for _ in 0..2 {
            assert_eq!(
                client
                    .send(Request::get(server.url("/")), &never())
                    .unwrap()
                    .text(16)
                    .unwrap(),
                "ok"
            );
        }
        assert_eq!(server.accepted(), 2);
        assert_eq!(client.inner.pool.count(), 0);
    }

    #[test]
    fn a_stale_pooled_connection_is_retried_on_a_fresh_one() {
        let server = TestServer::start(|mut peer| {
            if peer.read_request().is_some() {
                peer.send(&ok_with_length(format!("conn{}", peer.index).as_bytes()));
            }
            // The server closes the idle connection after one response.
        });
        let client = client();
        assert_eq!(
            client
                .send(Request::get(server.url("/")), &never())
                .unwrap()
                .text(16)
                .unwrap(),
            "conn0"
        );
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(
            client
                .send(Request::get(server.url("/")), &never())
                .unwrap()
                .text(16)
                .unwrap(),
            "conn1"
        );
        assert_eq!(server.accepted(), 2);
    }

    #[test]
    fn chunked_responses_with_trailers_stream() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
            peer.send(b"5\r\nhel");
            std::thread::sleep(Duration::from_millis(10));
            peer.send(b"lo\r\n6\r\n world\r\n0\r\nX-Done: yes\r\n\r\n");
            peer.hold_open();
        });
        let mut response = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        let text = response.body.read_to_end(64).unwrap();
        assert_eq!(text, b"hello world");
        assert_eq!(
            response
                .body
                .trailers()
                .and_then(|trailers| trailers.get("x-done")),
            Some("yes")
        );
        assert!(response.body.is_finished());
    }

    #[test]
    fn bodiless_statuses_and_head_requests_return_an_empty_body_and_keep_the_connection() {
        let server = TestServer::start(|mut peer| {
            while let Some((head, _)) = peer.read_request() {
                if head.starts_with("HEAD") {
                    peer.send(&response("200 OK", &[("Content-Length", "1234")], b""));
                } else if head.contains("/nocontent") {
                    peer.send(&response("204 No Content", &[], b""));
                } else if head.contains("/notmodified") {
                    peer.send(&response(
                        "304 Not Modified",
                        &[("Content-Length", "55")],
                        b"",
                    ));
                } else {
                    peer.send(&ok_with_length(b"after"));
                }
            }
        });
        let client = client();
        let head = client
            .send(Request::new("HEAD", server.url("/")), &never())
            .unwrap();
        assert_eq!(head.headers.get("content-length"), Some("1234"));
        assert_eq!(head.bytes(16).unwrap(), b"");
        assert_eq!(
            client
                .send(Request::get(server.url("/nocontent")), &never())
                .unwrap()
                .status,
            204
        );
        assert_eq!(
            client
                .send(Request::get(server.url("/notmodified")), &never())
                .unwrap()
                .status,
            304
        );
        assert_eq!(
            client
                .send(Request::get(server.url("/x")), &never())
                .unwrap()
                .text(16)
                .unwrap(),
            "after"
        );
        assert_eq!(server.accepted(), 1);
    }

    #[test]
    fn continue_100_is_skipped_and_an_early_final_answer_is_read() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 100 Continue\r\n\r\n");
            peer.send(&ok_with_length(b"final"));
        });
        let response = client()
            .send(Request::post(server.url("/"), b"x".to_vec()), &never())
            .unwrap();
        assert_eq!(response.text(16).unwrap(), "final");
    }

    #[test]
    fn a_close_delimited_body_is_read_to_the_end() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nuntil ");
            std::thread::sleep(Duration::from_millis(10));
            peer.send(b"close");
        });
        let client = client();
        assert_eq!(
            client
                .send(Request::get(server.url("/")), &never())
                .unwrap()
                .text(64)
                .unwrap(),
            "until close"
        );
        assert_eq!(client.inner.pool.count(), 0);
    }

    #[test]
    fn a_compressed_response_keeps_its_status_and_fails_the_read() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(&response(
                "429 Too Many Requests",
                &[
                    ("Content-Encoding", "gzip"),
                    ("Content-Length", "4"),
                    ("Retry-After", "7"),
                ],
                b"\x1f\x8b\x08\x00",
            ));
        });
        let response = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        assert_eq!(response.status, 429);
        assert_eq!(response.headers.get("retry-after"), Some("7"));
        let err = response.bytes(64).unwrap_err();
        assert!(
            matches!(err, NetError::Unsupported(ref text) if text.contains("gzip")),
            "{err}"
        );
    }

    #[test]
    fn response_head_limits_surface_as_protocol_errors() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            let mut head = b"HTTP/1.1 200 OK\r\n".to_vec();
            for index in 0..400 {
                head.extend_from_slice(format!("X-H{index}: v\r\n").as_bytes());
            }
            head.extend_from_slice(b"\r\n");
            peer.send(&head);
        });
        let err = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap_err();
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"garbage that is not http\r\n\r\n");
        });
        assert!(matches!(
            client().send(Request::get(server.url("/")), &never()),
            Err(NetError::Protocol(_))
        ));
    }

    #[test]
    fn manual_redirects_are_returned_and_followed_redirects_resolve_location() {
        let server = TestServer::start(|mut peer| {
            while let Some((head, body)) = peer.read_request() {
                let line = head.lines().next().unwrap_or("").to_string();
                if line.starts_with("POST /start") {
                    peer.send(&response(
                        "302 Found",
                        &[("Location", "/final?from=start"), ("Content-Length", "5")],
                        b"moved",
                    ));
                } else if line.starts_with("GET /hop1") {
                    peer.send(&response(
                        "307 Temporary Redirect",
                        &[("Location", "/hop2"), ("Content-Length", "0")],
                        b"",
                    ));
                } else if line.starts_with("GET /hop2") {
                    peer.send(&response(
                        "308 Permanent Redirect",
                        &[("Location", "/hop1"), ("Content-Length", "0")],
                        b"",
                    ));
                } else {
                    let seen = format!(
                        "{line}|{}|{}",
                        String::from_utf8_lossy(&body),
                        head.contains("Authorization")
                    );
                    peer.send(&ok_with_length(seen.as_bytes()));
                }
            }
        });
        let client = client();
        let manual = client
            .send(
                Request::post(server.url("/start"), b"payload".to_vec()),
                &never(),
            )
            .unwrap();
        assert_eq!(manual.status, 302);
        assert_eq!(manual.headers.get("location"), Some("/final?from=start"));
        assert!(!manual.redirected);
        assert_eq!(manual.text(16).unwrap(), "moved");
        let followed = client
            .send(
                Request::post(server.url("/start"), b"payload".to_vec())
                    .header("Authorization", "Bearer k")
                    .with_redirect(Redirect::Follow { max: 5 }),
                &never(),
            )
            .unwrap();
        assert!(followed.redirected);
        assert_eq!(followed.url.pathname(), "/final");
        assert_eq!(
            followed.text(256).unwrap(),
            "GET /final?from=start HTTP/1.1||true",
            "a 302 turns POST into GET and drops the body"
        );
        let looped = client.send(
            Request::get(server.url("/hop1")).with_redirect(Redirect::Follow { max: 3 }),
            &never(),
        );
        assert!(
            matches!(looped, Err(NetError::TooManyRedirects { limit: 3 })),
            "{looped:?}"
        );
    }

    #[test]
    fn a_307_keeps_method_and_body_and_a_cross_origin_hop_drops_credentials() {
        let target = TestServer::start(|mut peer| {
            let (head, body) = peer.read_request().unwrap();
            let seen = format!(
                "{}|{}|auth={}",
                head.lines().next().unwrap_or(""),
                String::from_utf8_lossy(&body),
                head.to_ascii_lowercase().contains("authorization")
            );
            peer.send(&ok_with_length(seen.as_bytes()));
        });
        let location = target.url("/landed").to_string();
        let origin = TestServer::start(move |mut peer| {
            peer.read_request().unwrap();
            peer.send(&response(
                "307 Temporary Redirect",
                &[("Location", &location), ("Content-Length", "0")],
                b"",
            ));
        });
        let response = client()
            .send(
                Request::post(origin.url("/x"), b"keep me".to_vec())
                    .header("Authorization", "Bearer secret")
                    .with_redirect(Redirect::Follow { max: 2 }),
                &never(),
            )
            .unwrap();
        assert_eq!(
            response.text(256).unwrap(),
            "POST /landed HTTP/1.1|keep me|auth=false"
        );
    }

    #[test]
    fn urls_with_credentials_and_unknown_schemes_are_refused() {
        let with_credentials = Url::parse("http://user:pass@127.0.0.1:9/").unwrap();
        assert!(matches!(
            client().send(Request::get(with_credentials), &never()),
            Err(NetError::InvalidUrl(_))
        ));
        let ftp = Url::parse("ftp://127.0.0.1/").unwrap();
        assert!(matches!(
            client().send(Request::get(ftp), &never()),
            Err(NetError::Unsupported(_))
        ));
        let file = Url::parse("file:///etc/hosts").unwrap();
        assert!(matches!(
            client().send(Request::get(file), &never()),
            Err(NetError::Unsupported(_))
        ));
    }

    /// The text of the refusal of `url`, and which of the invented secrets it holds.
    fn refusal(url: Url) -> (String, Vec<&'static str>) {
        let text = client()
            .send(Request::get(url), &never())
            .map(|_| ())
            .expect_err("the address is refused")
            .to_string();
        let held = [
            ("visitor", "the user name"),
            ("gooseberry", "the password"),
            ("elderflower", "the query"),
            ("rosehip", "the fragment"),
        ]
        .into_iter()
        .filter(|(secret, _)| text.contains(secret))
        .map(|(_, name)| name)
        .collect();
        (text, held)
    }

    #[test]
    fn the_refusal_of_credentials_names_the_address_without_them() {
        let address = "http://visitor:gooseberry@127.0.0.1:9/a/b?token=elderflower#rosehip";
        let (text, held) = refusal(Url::parse(address).unwrap());
        assert!(held.is_empty(), "the text holds {}", held.join(", "));
        assert!(text.contains("http://127.0.0.1:9/a/b?...#...: a request cannot"));
    }

    #[test]
    fn the_refusal_of_an_address_without_a_host_leaves_its_query_out() {
        let address = "http://127.0.0.1:9/a/b?token=elderflower#rosehip";
        let (text, held) = refusal(Url::parse(address).unwrap().without_host());
        assert!(held.is_empty(), "the text holds {}", held.join(", "));
        assert!(text.ends_with("/a/b?...#...: the URL has no host"));
    }

    #[test]
    fn connection_refused_is_a_connect_error() {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let url = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let err = client().send(Request::get(url), &never()).unwrap_err();
        assert!(matches!(err, NetError::Connect { .. }), "{err}");
        assert_eq!(err.code(), "ECONNREFUSED");
    }

    #[test]
    fn a_pre_cancelled_token_never_connects() {
        let server = echo_server();
        let token = never();
        token.cancel(CancelReason::User);
        let err = client()
            .send(Request::get(server.url("/")), &token)
            .unwrap_err();
        assert!(err.is_cancelled());
        assert_eq!(server.accepted(), 0);
    }

    #[test]
    fn a_server_that_never_answers_trips_the_headers_idle_timeout() {
        let server = TestServer::start(|mut peer| {
            let _ = peer.read_request();
            peer.hold_open();
        });
        let started = Instant::now();
        let err = quick_client(60)
            .send(Request::get(server.url("/")), &never())
            .unwrap_err();
        let waited = started.elapsed();
        assert!(matches!(err, NetError::Timeout(Phase::Headers)), "{err}");
        assert!(waited < Duration::from_millis(250), "{waited:?}");
    }

    #[test]
    fn a_stalled_stream_trips_the_body_idle_timeout_after_data_arrived() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n");
            peer.send(b"d\r\ndata: hello\n\n\r\n");
            peer.hold_open();
        });
        let mut response = quick_client(60)
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        let mut stream = SseStream::new(std::mem::replace(&mut response.body, Body::empty()));
        let first = stream.next(&never()).unwrap().unwrap();
        assert_eq!(first.data, "hello");
        let started = Instant::now();
        let err = stream.next(&never()).unwrap_err();
        assert!(matches!(err, NetError::Timeout(Phase::Body)), "{err}");
        assert!(started.elapsed() < Duration::from_millis(250));
    }

    #[test]
    fn cancelling_in_the_middle_of_a_streamed_body_returns_within_200_ms() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n");
            peer.hold_open();
        });
        let token = CancelToken::new();
        let mut response = client()
            .send(Request::get(server.url("/")), &token)
            .unwrap();
        let mut buf = [0u8; 16];
        let count = response.body.read(&mut buf, &never()).unwrap();
        assert_eq!(&buf[..count], b"abcd");
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = response.body.read(&mut buf, &never()).unwrap_err();
        let waited = started.elapsed();
        canceller.join().unwrap();
        assert!(
            matches!(err, NetError::Cancelled(CancelReason::User)),
            "{err}"
        );
        assert!(
            waited < Duration::from_millis(200),
            "returned after {waited:?}"
        );
    }

    #[test]
    fn cancelling_while_waiting_for_the_response_head_returns_within_200_ms() {
        let server = TestServer::start(|mut peer| {
            let _ = peer.read_request();
            peer.hold_open();
        });
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            remote.cancel(CancelReason::Superseded);
        });
        let started = Instant::now();
        let err = client()
            .send(Request::get(server.url("/")), &token)
            .unwrap_err();
        let waited = started.elapsed();
        canceller.join().unwrap();
        assert!(
            matches!(err, NetError::Cancelled(CancelReason::Superseded)),
            "{err}"
        );
        assert!(
            waited < Duration::from_millis(200),
            "returned after {waited:?}"
        );
    }

    #[test]
    fn the_total_timeout_covers_a_body_that_keeps_trickling() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(2)
                && !peer.stop.load(std::sync::atomic::Ordering::SeqCst)
            {
                peer.send(b"x");
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let client = Client::new(ClientOptions {
            total_timeout: Some(Duration::from_millis(100)),
            idle_timeout: Some(Duration::from_millis(500)),
            ..ClientOptions::default()
        });
        let started = Instant::now();
        let response = client
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        let err = response.bytes(4096).unwrap_err();
        assert!(matches!(err, NetError::Timeout(Phase::Total)), "{err}");
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn a_request_can_override_the_timeouts_of_the_client() {
        let server = TestServer::start(|mut peer| {
            let _ = peer.read_request();
            peer.hold_open();
        });
        let mut request = Request::get(server.url("/"));
        request.idle_timeout = Some(Duration::from_millis(50));
        let err = client().send(request, &never()).unwrap_err();
        assert!(matches!(err, NetError::Timeout(Phase::Headers)), "{err}");
        assert_eq!(
            effective(Some(Duration::ZERO), Some(Duration::from_secs(1))),
            None
        );
        assert_eq!(
            effective(None, Some(Duration::from_secs(1))),
            Some(Duration::from_secs(1))
        );
    }

    /// Fills the accept queue of a listener so that further connects hang (SYNs are dropped).
    fn saturate(listener: &TcpListener) -> Option<Vec<TcpStream>> {
        let addr = listener.local_addr().ok()?;
        let mut held = Vec::new();
        for _ in 0..4096 {
            match TcpStream::connect_timeout(&addr, Duration::from_millis(30)) {
                Ok(stream) => held.push(stream),
                Err(_) => return Some(held),
            }
        }
        None
    }

    #[test]
    fn the_connect_timeout_fires_when_no_address_answers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let Some(_held) = saturate(&listener) else {
            eprintln!(
                "note: the accept queue of this kernel cannot be saturated; connect timeout not exercised"
            );
            return;
        };
        let url = Url::parse(&format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        ))
        .unwrap();
        let client = Client::new(ClientOptions {
            connect_timeout: Some(Duration::from_millis(80)),
            ..ClientOptions::default()
        });
        let started = Instant::now();
        let err = client
            .send(Request::get(url.clone()), &never())
            .unwrap_err();
        let waited = started.elapsed();
        assert!(matches!(err, NetError::Timeout(Phase::Connect)), "{err}");
        assert!(
            waited >= Duration::from_millis(60) && waited < Duration::from_millis(250),
            "{waited:?}"
        );
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            remote.cancel(CancelReason::User);
        });
        let patient = Client::new(ClientOptions {
            connect_timeout: None,
            ..ClientOptions::default()
        });
        let started = Instant::now();
        let err = patient.send(Request::get(url), &token).unwrap_err();
        canceller.join().unwrap();
        assert!(err.is_cancelled(), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "cancel during connect took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_connect_race_falls_through_to_the_next_address() {
        let live = TestServer::start(|mut peer| peer.hold_open());
        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_addr = dead.local_addr().unwrap();
        drop(dead);
        let ctl = Ctl::new(Arc::new(SystemClock::new()), None);
        let stream =
            connect_race(&[dead_addr, live.addr], &ctl, "127.0.0.1", live.addr.port()).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), live.addr);
        let err = connect_race(&[dead_addr], &ctl, "127.0.0.1", dead_addr.port()).unwrap_err();
        assert_eq!(err.code(), "ECONNREFUSED");
        let err = connect_race(&[], &ctl, "127.0.0.1", 1).unwrap_err();
        assert!(matches!(err, NetError::Connect { .. }));
    }

    #[test]
    fn the_connect_race_reaches_an_ipv6_listener_and_prefers_a_working_family() {
        let Ok(listener) = TcpListener::bind("[::1]:0") else {
            eprintln!(
                "note: this host has no IPv6 loopback; the IPv6 connect path was not exercised"
            );
            return;
        };
        let v6 = listener.local_addr().unwrap();
        let ctl = Ctl::new(Arc::new(SystemClock::new()), None);
        let stream = connect_race(&[v6], &ctl, "::1", v6.port()).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), v6);
        let dead_v4 = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let stream = connect_race(&[dead_v4, v6], &ctl, "localhost", v6.port()).unwrap();
        assert_eq!(
            stream.peer_addr().unwrap(),
            v6,
            "a refused IPv4 address hands over to IPv6 at once"
        );
    }

    #[test]
    fn server_sent_events_stream_through_the_client() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nTransfer-Encoding: chunked\r\n\r\n");
            for event in [
                "event: message_start\ndata: {\"a\":1}\n\n",
                ": ping\n\n",
                "data: line1\ndata: line2\n\n",
                "data: [DONE]\n\n",
            ] {
                peer.send(format!("{:x}\r\n{event}\r\n", event.len()).as_bytes());
                std::thread::sleep(Duration::from_millis(3));
            }
            peer.send(b"0\r\n\r\n");
        });
        let mut response = client()
            .send(Request::get(server.url("/v1/stream")), &never())
            .unwrap();
        let mut stream = SseStream::new(std::mem::replace(&mut response.body, Body::empty()));
        let mut events = Vec::new();
        while let Some(event) = stream.next(&never()).unwrap() {
            events.push((event.event, event.data));
        }
        assert_eq!(
            events,
            [
                (Some("message_start".to_string()), "{\"a\":1}".to_string()),
                (None, "line1\nline2".to_string()),
                (None, "[DONE]".to_string()),
            ]
        );
    }

    #[test]
    fn a_101_response_hands_out_the_connection() {
        let server = TestServer::start(|mut peer| {
            let (head, _) = peer.read_request().unwrap();
            assert!(
                head.to_ascii_lowercase().contains("upgrade: websocket"),
                "{head}"
            );
            peer.send(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\nWELCOME");
            let mut buf = [0u8; 4];
            peer.stream.set_read_timeout(None).unwrap();
            peer.stream.read_exact(&mut buf).unwrap();
            peer.send(&buf);
        });
        let request = Request::get(server.url("/ws"))
            .header("Upgrade", "websocket")
            .header("Connection", "Upgrade");
        let response = client().send(request, &never()).unwrap();
        assert_eq!(response.status, 101);
        let mut upgraded = response.into_upgraded().unwrap();
        let mut welcome = [0u8; 7];
        upgraded.read_exact(&mut welcome).unwrap();
        assert_eq!(&welcome, b"WELCOME");
        upgraded.write_all(b"ping").unwrap();
        let mut echoed = [0u8; 4];
        upgraded.read_exact(&mut echoed).unwrap();
        assert_eq!(&echoed, b"ping");
        let plain_server = echo_server();
        let plain = client()
            .send(Request::get(plain_server.url("/")), &never())
            .unwrap();
        assert!(matches!(plain.into_upgraded(), Err(NetError::Protocol(_))));
    }

    #[test]
    fn error_for_status_and_text_decoding() {
        let server = TestServer::start(|mut peer| {
            while peer.read_request().is_some() {
                peer.send(&response(
                    "503 Service Unavailable",
                    &[("Content-Length", "8")],
                    b"\xef\xbb\xbfbusy\xff",
                ));
            }
        });
        let response = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        assert!(!response.ok());
        let err = response.error_for_status().unwrap_err();
        assert!(matches!(err, NetError::Status { status: 503, .. }));
        assert_eq!(err.to_string(), "HTTP status 503 Service Unavailable");
        let again = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap();
        assert_eq!(again.text(64).unwrap(), "busy\u{fffd}");
    }

    #[test]
    fn oversized_bodies_fail_with_too_large() {
        let server = TestServer::start(|mut peer| {
            peer.read_request().unwrap();
            peer.send(&ok_with_length(&[b'a'; 100]));
        });
        let err = client()
            .send(Request::get(server.url("/")), &never())
            .unwrap()
            .bytes(50)
            .unwrap_err();
        assert!(matches!(err, NetError::TooLarge { limit: 50 }));
    }

    #[test]
    fn a_plain_http_target_through_an_http_proxy_uses_the_absolute_form() {
        let proxy = TestServer::start(|mut peer| {
            let (head, _) = peer.read_request().unwrap();
            let first = head.lines().next().unwrap_or("").to_string();
            let auth = head
                .lines()
                .find(|line| line.starts_with("Proxy-Authorization:"))
                .unwrap_or("")
                .to_string();
            peer.send(&ok_with_length(format!("{first}|{auth}").as_bytes()));
        });
        let settings = format!("http://alice:secret@127.0.0.1:{}", proxy.addr.port());
        let client = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some(&settings), None)),
            ..ClientOptions::default()
        });
        let url = Url::parse("http://origin.invalid:8081/path?q=1#frag").unwrap();
        let text = client
            .send(Request::get(url), &never())
            .unwrap()
            .text(512)
            .unwrap();
        assert_eq!(
            text,
            "GET http://origin.invalid:8081/path?q=1 HTTP/1.1|Proxy-Authorization: Basic YWxpY2U6c2VjcmV0"
        );
    }

    #[test]
    fn no_proxy_bypasses_the_proxy() {
        let origin = echo_server();
        let proxy = TestServer::start(|mut peer| {
            let _ = peer.read_request();
            peer.send(&ok_with_length(b"proxied"));
        });
        let settings = format!("http://127.0.0.1:{}", proxy.addr.port());
        let client = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(
                Some(&settings),
                Some("127.0.0.1"),
            )),
            ..ClientOptions::default()
        });
        let text = client
            .send(Request::get(origin.url("/direct")), &never())
            .unwrap()
            .text(256)
            .unwrap();
        assert_eq!(text, "GET /direct HTTP/1.1|");
        assert_eq!(proxy.accepted(), 0);
    }

    /// A SOCKS5 proxy that connects to the requested address and relays.
    fn socks5_server(requests: Arc<Mutex<Vec<String>>>) -> TestServer {
        TestServer::start(move |mut peer| {
            let mut greeting = [0u8; 2];
            peer.stream.read_exact(&mut greeting).unwrap();
            let mut methods = vec![0u8; usize::from(greeting[1])];
            peer.stream.read_exact(&mut methods).unwrap();
            peer.send(&[5, 0]);
            let mut head = [0u8; 4];
            peer.stream.read_exact(&mut head).unwrap();
            let host = match head[3] {
                1 => {
                    let mut octets = [0u8; 4];
                    peer.stream.read_exact(&mut octets).unwrap();
                    format!("{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3])
                }
                3 => {
                    let mut length = [0u8; 1];
                    peer.stream.read_exact(&mut length).unwrap();
                    let mut name = vec![0u8; usize::from(length[0])];
                    peer.stream.read_exact(&mut name).unwrap();
                    String::from_utf8_lossy(&name).into_owned()
                }
                other => panic!("unexpected address type {other}"),
            };
            let mut port = [0u8; 2];
            peer.stream.read_exact(&mut port).unwrap();
            let port = u16::from_be_bytes(port);
            requests
                .lock()
                .unwrap()
                .push(format!("{host}:{port} atyp={}", head[3]));
            let upstream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            peer.send(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
            let (mut from_client, mut to_client) = (
                peer.stream.try_clone().unwrap(),
                peer.stream.try_clone().unwrap(),
            );
            let (mut to_origin, mut from_origin) = (upstream.try_clone().unwrap(), upstream);
            let pump = std::thread::spawn(move || {
                let _ = io::copy(&mut from_origin, &mut to_client);
                let _ = to_client.shutdown(std::net::Shutdown::Both);
            });
            let _ = io::copy(&mut from_client, &mut to_origin);
            let _ = to_origin.shutdown(std::net::Shutdown::Both);
            let _ = pump.join();
        })
    }

    #[test]
    fn a_socks5_proxy_tunnels_a_plain_http_request() {
        let origin = echo_server();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let proxy = socks5_server(seen.clone());
        let local = format!("socks5://127.0.0.1:{}", proxy.addr.port());
        let client = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some(&local), None)),
            ..ClientOptions::default()
        });
        let text = client
            .send(Request::get(origin.url("/through-socks")), &never())
            .unwrap()
            .text(256)
            .unwrap();
        assert_eq!(text, "GET /through-socks HTTP/1.1|");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("127.0.0.1:{} atyp=1", origin.addr.port())]
        );
        let remote = format!("socks5h://127.0.0.1:{}", proxy.addr.port());
        let by_name = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some(&remote), None)),
            ..ClientOptions::default()
        });
        let url = Url::parse(&format!("http://localhost:{}/by-name", origin.addr.port())).unwrap();
        let text = by_name
            .send(Request::get(url), &never())
            .unwrap()
            .text(256)
            .unwrap();
        assert_eq!(text, "GET /by-name HTTP/1.1|");
        assert_eq!(
            seen.lock().unwrap()[1],
            format!("localhost:{} atyp=3", origin.addr.port())
        );
    }

    #[test]
    fn an_https_target_through_an_http_proxy_asks_for_a_connect_tunnel() {
        let (lines_tx, lines_rx) = std::sync::mpsc::channel();
        let lines_tx = Mutex::new(lines_tx);
        let proxy = TestServer::start(move |mut peer| {
            let (head, _) = peer.read_request().unwrap();
            let _ = lines_tx.lock().unwrap().send(head);
            peer.send(b"HTTP/1.1 200 Connection established\r\n\r\n");
        });
        let settings = format!("http://127.0.0.1:{}", proxy.addr.port());
        let client = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some(&settings), None)),
            ..ClientOptions::default()
        });
        let url = Url::parse("https://api.example.invalid/v1").unwrap();
        let err = client.send(Request::get(url), &never()).unwrap_err();
        let connect = lines_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            connect.starts_with("CONNECT api.example.invalid:443 HTTP/1.1\r\n"),
            "{connect}"
        );
        assert!(
            matches!(err, NetError::Tls { .. } | NetError::Io(_)),
            "the TLS handshake with a closing peer fails: {err}"
        );
    }

    /// A fake HTTP proxy: answers one `CONNECT` with `200` and relays bytes both ways to
    /// `origin` (whatever host the request names). Every request head it saw goes to `heads`.
    fn connect_proxy(origin: SocketAddr, heads: std::sync::mpsc::Sender<String>) -> TestServer {
        let heads = Mutex::new(heads);
        TestServer::start(move |mut peer| {
            let Some((head, _)) = peer.read_request() else {
                return;
            };
            let _ = heads.lock().unwrap().send(head.clone());
            if !head.starts_with("CONNECT ") {
                peer.send(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                return;
            }
            let upstream = TcpStream::connect(origin).unwrap();
            peer.send(b"HTTP/1.1 200 Connection established\r\n\r\n");
            let limit = Some(Duration::from_secs(5));
            peer.stream.set_read_timeout(limit).unwrap();
            upstream.set_read_timeout(limit).unwrap();
            let (mut down_read, mut up_write) = (
                peer.stream.try_clone().unwrap(),
                upstream.try_clone().unwrap(),
            );
            let uplink = std::thread::spawn(move || {
                let _ = io::copy(&mut down_read, &mut up_write);
                let _ = up_write.shutdown(std::net::Shutdown::Write);
            });
            let (mut up_read, mut down_write) = (upstream, peer.stream.try_clone().unwrap());
            let _ = io::copy(&mut up_read, &mut down_write);
            let _ = down_write.shutdown(std::net::Shutdown::Write);
            uplink.join().unwrap();
        })
    }

    #[test]
    fn a_websocket_through_an_http_proxy_uses_a_connect_tunnel() {
        use crate::server::{IncomingRequest, ResponseWriter, Server};
        use crate::ws::{self, Message, WsOptions};
        let server = Server::bind("127.0.0.1:0").unwrap();
        let origin = server.local_addr();
        let stop = CancelToken::new();
        let token = stop.clone();
        let origin_thread = std::thread::spawn(move || {
            server.serve(
                |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                    let socket = ws::accept(request, response, &WsOptions::default())?;
                    loop {
                        match socket.recv(request.cancel())? {
                            Message::Text(text) => socket.send_text(&format!("echo {text}"))?,
                            Message::Close(_) => return Ok(()),
                            _ => {}
                        }
                    }
                },
                &token,
            )
        });
        let (heads_tx, heads_rx) = std::sync::mpsc::channel();
        let proxy = connect_proxy(origin, heads_tx);
        let settings = format!("http://alice:secret@127.0.0.1:{}", proxy.addr.port());
        let client = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some(&settings), None)),
            ..ClientOptions::default()
        });
        let url = format!("ws://origin.invalid:{}/chat", origin.port());
        let socket = ws::connect(&client, &url, &WsOptions::default(), &never()).unwrap();
        let head = heads_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            head.starts_with(&format!(
                "CONNECT origin.invalid:{} HTTP/1.1\r\n",
                origin.port()
            )),
            "{head}"
        );
        assert!(
            head.contains("Proxy-Authorization: Basic YWxpY2U6c2VjcmV0\r\n"),
            "{head}"
        );
        socket.send_text("over the tunnel").unwrap();
        assert_eq!(
            socket.recv(&never()).unwrap(),
            Message::Text("echo over the tunnel".to_string())
        );
        socket.close(1000, "done").unwrap();
        drop(socket);
        assert!(
            heads_rx.try_recv().is_err(),
            "one CONNECT, no other request"
        );
        stop.cancel(CancelReason::Shutdown);
        let served = origin_thread.join().unwrap();
        assert!(
            matches!(served, Err(NetError::Cancelled(_))),
            "serve ends with Cancelled once every connection is over: {served:?}"
        );
    }

    #[test]
    fn websocket_handshakes_tunnel_and_plain_requests_keep_the_absolute_form() {
        let proxied = Client::new(ClientOptions {
            proxy: Some(ProxyConfig::from_settings(Some("http://127.0.0.1:9"), None)),
            ..ClientOptions::default()
        });
        let cases = [
            ("http://h.invalid/", None, false),
            ("http://h.invalid/", Some("websocket"), true),
            ("http://h.invalid/", Some("h2c"), false),
            ("ws://h.invalid/", None, true),
            ("wss://h.invalid/", None, true),
            ("https://h.invalid/", None, true),
        ];
        for (url, upgrade, tunnel) in cases {
            let route = proxied.route(&Url::parse(url).unwrap(), upgrade).unwrap();
            assert_eq!(
                (route.tunnel, route.absolute_form, route.key.tunnel),
                (tunnel, !tunnel, tunnel),
                "{url} upgrade {upgrade:?}"
            );
        }
        let direct = client().route(&Url::parse("ws://h.invalid/").unwrap(), None);
        let direct = direct.unwrap();
        assert!(!direct.tunnel && !direct.absolute_form && direct.proxy.is_none());
    }

    #[test]
    fn options_have_the_documented_defaults() {
        let options = ClientOptions::default();
        assert_eq!(options.connect_timeout, Some(Duration::from_secs(10)));
        assert_eq!(options.idle_timeout, Some(Duration::from_secs(300)));
        assert_eq!(options.total_timeout, None);
        assert!(options.proxy.is_none() && options.tls.is_none());
        assert!(format!("{options:?}").contains("max_idle_per_host"));
        let cloned = Client::new(options).clone();
        assert!(format!("{cloned:?}").contains("Client"));
        assert_eq!(cloned.options().max_idle_per_host, 8);
    }
}
