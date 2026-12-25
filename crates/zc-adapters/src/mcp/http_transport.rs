//! The client transports of remote MCP servers, written here in place of the MCP SDK 2.0.0
//! (`@modelcontextprotocol/client`) ones the original constructs in `mcp/index.ts`
//! (`createTransport`): [`StreamableHttpClientTransport`] (`StreamableHTTPClientTransport`)
//! and [`SseClientTransport`] (`SSEClientTransport`), on the fetch the adapter hands in
//! ([`HttpTransportOptions::fetch`]) and `zc-net`'s server-sent events parser, with threads
//! instead of promises. Where the requests go and the texts of a failed one behind a proxy are
//! those of lanes/t23/mcp_fetch_node_probe.out (44 rows, node; 24.14.0 is not measured).
//!
//! The wire behaviour is the one recorded by lanes/t22/sdk_http_probe.ts against a server of
//! the probe on 127.0.0.1 (rows in lanes/t22/sdk_http_probe.out; the tests below replay the
//! same exchanges against a server of the test and compare).
//!
//! Both transports deliver what the SDK hands to `onmessage`, `onerror` and `onclose` as
//! [`TransportEvent`]s to the listener of `stdio_transport.rs`, so the JSON-RPC client of
//! `index.rs` runs over all three.
//!
//! Differences from the SDK:
//! - RECORDED DEVIATION: the refusal of an address names it through `address_for_message`, without
//!   user name, password and the content of its query.
//! - The auth provider is the [`McpAuthProvider`] of `oauth_provider.rs` (the original passes
//!   `createMcpOAuthTokenProvider`, an `AuthProvider` with `token` and `onUnauthorized`). The
//!   step-up of a 403 `insufficient_scope` needs an `OAuthClientProvider`, which the original
//!   never passes; so, as in the SDK for a plain `AuthProvider`, that answer fails with
//!   `McpOAuthError::InsufficientScope`.
//! - An error thrown by the auth provider (the SDK marks it as an auth seam escape) is kept and
//!   handed out by [`StreamableHttpClientTransport::take_auth_error`] /
//!   [`SseClientTransport::take_auth_error`], so the adapter can start the interactive
//!   authorization; `send` answers its message.
//! - Per-request headers (`TransportSendOptions.headers`), the request signal, resumption tokens
//!   of `send`, the reconnection scheduler option, the 2026 body-derived headers
//!   (`mcp-method`, `mcp-name`) and the 400 body of a modern request are not ported: the
//!   adapter never uses them (it speaks the 2025-11-25 revision; decision O3 of BRIEF-13).
//! - `Accept: */*` on DELETE and on the SSE transport's POST is the default of the fetch
//!   runtime (recorded under bun; undici does the same, read, not probed); sent here too.
//! - The SSE transport reads the stream itself instead of the `eventsource` package: when the
//!   stream ends the transport closes (the package reconnects after its retry delay; read, not
//!   probed). A 401 of the stream with a provider calls `onUnauthorized` once and starts again
//!   once (the SDK repeats for as long as the provider succeeds).
//! - `WWW-Authenticate` parameters are parsed as the SDK's `extractWWWAuthenticateParams`
//!   (read, not probed beyond the rows).
//! - The error texts are the SDK's (rows B and C); the error classes are [`HttpTransportError`]
//!   variants with the SDK's `code` strings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::Value;
use zc_net::body::Body;
use zc_net::client::Request;
use zc_net::error::NetError;
use zc_net::fetch::{FetchBody, FetchRequest, decode_text};
use zc_net::headers::Headers;
use zc_net::sse::SseStream;
use zc_net::url::{Url, address_for_message};
use zc_rt::{CancelReason, CancelToken};

use super::network::{McpNetworkEnvOptions, create_mcp_transport_fetch};
use super::oauth_errors::McpOAuthError;
use super::oauth_provider::McpAuthProvider;
use super::stdio_transport::{TransportEvent, TransportListener};
use crate::network::proxy_fetch::{NetworkFetch, NetworkFetchError};

const BODY_LIMIT: usize = 64 << 20;

/// The SDK's `DEFAULT_STREAMABLE_HTTP_RECONNECTION_OPTIONS`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReconnectionOptions {
    pub initial_reconnection_delay_ms: u64,
    pub max_reconnection_delay_ms: u64,
    pub reconnection_delay_grow_factor: f64,
    pub max_retries: u32,
}

impl Default for ReconnectionOptions {
    fn default() -> Self {
        ReconnectionOptions {
            initial_reconnection_delay_ms: 1_000,
            max_reconnection_delay_ms: 30_000,
            reconnection_delay_grow_factor: 1.5,
            max_retries: 2,
        }
    }
}

/// The failures of a transport, with the SDK's texts.
#[derive(Debug, Clone, PartialEq)]
pub enum HttpTransportError {
    /// `UnauthorizedError` (`Unauthorized`).
    Unauthorized,
    /// An error of the auth provider (an auth seam escape).
    Auth(McpOAuthError),
    /// `SdkHttpError` / `SdkError` with the SDK's code (`CLIENT_HTTP_AUTHENTICATION`, ...).
    Sdk {
        code: &'static str,
        status: Option<u16>,
        message: String,
    },
    /// `SseError` (`SSE error: <message>`).
    Sse { code: Option<u16>, message: String },
    /// Any other error (`Error`).
    Other(String),
}

impl HttpTransportError {
    pub fn message(&self) -> String {
        match self {
            Self::Unauthorized => "Unauthorized".into(),
            Self::Auth(error) => error.message(),
            Self::Sdk { message, .. } | Self::Other(message) => message.clone(),
            Self::Sse { message, .. } => format!("SSE error: {message}"),
        }
    }

    pub fn code(&self) -> Option<String> {
        match self {
            Self::Sdk { code, .. } => Some((*code).to_string()),
            Self::Sse { code, .. } => code.map(|c| c.to_string()),
            _ => None,
        }
    }

    fn sdk(code: &'static str, status: Option<u16>, message: impl Into<String>) -> Self {
        Self::Sdk {
            code,
            status,
            message: message.into(),
        }
    }
}

/// The error a `fetch` rejects with. The global one says `fetch failed` and keeps the reason in
/// its cause; the one of a proxy or a CA file names the reason itself.
impl From<NetworkFetchError> for HttpTransportError {
    fn from(error: NetworkFetchError) -> Self {
        Self::Other(match error {
            NetworkFetchError::Net(_) => "fetch failed".to_string(),
            named => named.to_string(),
        })
    }
}

/// The error of an event stream that does not open: the `eventsource` package puts the name of
/// a `TypeError` and its cause into the text.
fn stream_open_error(error: NetworkFetchError) -> HttpTransportError {
    let message = match &error {
        NetworkFetchError::Net(net) => {
            let cause = match net {
                NetError::Connect { target, .. } => {
                    Some(format!("connect {} {target}", net.code()))
                }
                NetError::Io(io) => stream_end(io.kind(), net.met()),
                _ => None,
            };
            match cause {
                Some(cause) => format!("TypeError: fetch failed: {cause}"),
                None => "TypeError: fetch failed".to_string(),
            }
        }
        named => named.to_string(),
    };
    HttpTransportError::Sse {
        code: None,
        message,
    }
}

/// How `fetch` names the cause of a connection that ended, asked without a proxy, by the kind of
/// the error and by where it was met (`NetError::met`); rows: lanes/t23/mcp_reset_node_probe.out,
/// node; 24.14.0 is not measured. A reset is "read ECONNRESET" wherever a read met it. One that a
/// later write met has no mark and no row, and names no cause. The port can hear a reset at once
/// at its read and not at its write, by timing. An end after the TLS handshake has no row either:
/// `met()` does not tell it from one over plain, and it gets the same text.
fn stream_end(
    kind: std::io::ErrorKind,
    met: Option<(zc_net::error::Phase, &str)>,
) -> Option<String> {
    use std::io::ErrorKind;
    use zc_net::error::Phase;
    let text = match (kind, met) {
        (ErrorKind::ConnectionReset, Some((Phase::Request, peer))) => {
            return Some(format!("connect ECONNRESET {peer}"));
        }
        (ErrorKind::ConnectionReset, Some(_)) => "read ECONNRESET",
        (ErrorKind::UnexpectedEof, Some((Phase::Tls, _))) => {
            "Client network socket disconnected before secure TLS connection was established"
        }
        (ErrorKind::UnexpectedEof, None) => "other side closed",
        _ => return None,
    };
    Some(text.to_string())
}

/// An answer to a request of a transport.
struct Response {
    status: u16,
    status_text: String,
    headers: Headers,
    body: Body,
}

impl Response {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// The options of both transports.
#[derive(Clone, Default)]
pub struct HttpTransportOptions {
    /// `requestInit.headers` (the server's configured headers), in order.
    pub headers: Vec<(String, String)>,
    pub auth_provider: Option<Arc<dyn McpAuthProvider>>,
    /// `fetch` (`None`: straight to the server, as for an empty environment).
    pub fetch: Option<NetworkFetch>,
    pub reconnection: Option<ReconnectionOptions>,
}

/// The `WWW-Authenticate` parameters the SDK reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WwwAuthenticateParams {
    pub resource_metadata_url: Option<String>,
    pub scope: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// `extractWWWAuthenticateParams(response)`.
pub fn extract_www_authenticate_params(headers: &Headers) -> WwwAuthenticateParams {
    let Some(header) = headers.get("www-authenticate") else {
        return WwwAuthenticateParams::default();
    };
    let Some((kind, rest)) = header.split_once(' ') else {
        return WwwAuthenticateParams::default();
    };
    if !kind.eq_ignore_ascii_case("bearer") || rest.is_empty() {
        return WwwAuthenticateParams::default();
    }
    let field = |name: &str| -> Option<String> {
        let needle = format!("{name}=");
        let mut search = 0;
        while let Some(found) = header[search..].find(&needle) {
            let at = search + found;
            let boundary = at == 0
                || header[..at]
                    .chars()
                    .last()
                    .is_some_and(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            let value = &header[at + needle.len()..];
            if boundary {
                if let Some(quoted) = value.strip_prefix('"') {
                    return quoted
                        .split('"')
                        .next()
                        .filter(|v| !v.is_empty())
                        .map(str::to_string);
                }
                let end = value
                    .find(|c: char| c.is_whitespace() || c == ',')
                    .unwrap_or(value.len());
                return (end > 0).then(|| value[..end].to_string());
            }
            search = at + needle.len();
        }
        None
    };
    WwwAuthenticateParams {
        resource_metadata_url: field("resource_metadata").filter(|url| Url::parse(url).is_ok()),
        scope: field("scope"),
        error: field("error"),
        error_description: field("error_description"),
    }
}

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// What both transports share: fetch, listener, provider, state of the close.
struct Shared {
    url: Url,
    options: HttpTransportOptions,
    fetch: NetworkFetch,
    listener: TransportListener,
    abort: CancelToken,
    closed: AtomicBool,
    auth_error: Mutex<Option<McpOAuthError>>,
    protocol_version: Mutex<Option<String>>,
}

impl Shared {
    fn new(
        url: &str,
        options: HttpTransportOptions,
        listener: TransportListener,
    ) -> Result<Self, String> {
        let url = Url::parse(url)
            .map_err(|e| format!("Invalid URL: {}", address_for_message(e.input())))?;
        let fetch = options
            .fetch
            .clone()
            .unwrap_or_else(|| create_mcp_transport_fetch(&McpNetworkEnvOptions::default()));
        Ok(Shared {
            url,
            options,
            fetch,
            listener,
            abort: CancelToken::new(),
            closed: AtomicBool::new(false),
            auth_error: Mutex::new(None),
            protocol_version: Mutex::new(None),
        })
    }

    fn error(&self, message: String) {
        (self.listener)(TransportEvent::Error(message));
    }

    fn deliver(&self, message: Value) {
        (self.listener)(TransportEvent::Message(message));
    }

    fn close(&self) {
        self.abort.cancel(CancelReason::Shutdown);
        if !self.closed.swap(true, Ordering::SeqCst) {
            (self.listener)(TransportEvent::Closed);
        }
    }

    fn escape(&self, error: McpOAuthError) -> HttpTransportError {
        *relock(&self.auth_error) = Some(error.clone());
        HttpTransportError::Auth(error)
    }

    /// `_commonHeaders()` without the session id: the bearer token, the protocol version, then
    /// the configured headers (which win).
    fn common_headers(&self) -> Result<Headers, HttpTransportError> {
        let mut headers = Headers::new();
        if let Some(provider) = &self.options.auth_provider {
            match provider.token(&self.abort) {
                Ok(Some(token)) if !token.is_empty() => {
                    headers.set("authorization", format!("Bearer {token}"))
                }
                Ok(_) => {}
                Err(error) => return Err(self.escape(error)),
            }
        }
        if let Some(version) = relock(&self.protocol_version).clone() {
            headers.set("mcp-protocol-version", version);
        }
        for (name, value) in &self.options.headers {
            headers.set(name.to_ascii_lowercase(), value.clone());
        }
        Ok(headers)
    }

    /// Sends a request through the transport's fetch. A proxy that refuses the tunnel to an
    /// `https` server is an answer with the proxy's status and an empty body.
    fn send_request(&self, request: Request) -> Result<Response, NetworkFetchError> {
        let mut fetch = FetchRequest::new(&request.method, &request.url.href());
        fetch.headers = request.headers;
        fetch.body = (request.method == "POST").then_some(FetchBody::Bytes(request.body));
        match (self.fetch)(fetch, &self.abort) {
            Ok(response) => Ok(Response {
                status: response.status,
                status_text: response.status_text.clone(),
                headers: response.headers.clone(),
                body: response.into_body(),
            }),
            Err(NetworkFetchError::TunnelRefused {
                status,
                status_text,
            }) => Ok(Response {
                status,
                status_text,
                headers: Headers::new(),
                body: Body::empty(),
            }),
            Err(error) => Err(error),
        }
    }

    fn on_unauthorized(&self) -> Result<(), HttpTransportError> {
        match &self.options.auth_provider {
            Some(provider) => provider
                .on_unauthorized(&self.abort)
                .map_err(|e| self.escape(e)),
            None => Err(HttpTransportError::Unauthorized),
        }
    }
}

fn body_text(mut response: Response) -> String {
    let bytes = response.body.read_to_end(BODY_LIMIT);
    decode_text(&bytes.unwrap_or_default())
}

fn media_type_essence(content_type: Option<&str>) -> Option<String> {
    content_type.map(|ct| {
        ct.split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    })
}

fn merge_accept(headers: &mut Headers, extra: &[&str]) {
    let mut types: Vec<String> = headers
        .get("accept")
        .map(|a| {
            a.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    for t in extra {
        types.push((*t).to_string());
    }
    let mut unique: Vec<String> = Vec::new();
    for t in types {
        if !unique.contains(&t) {
            unique.push(t);
        }
    }
    headers.set("accept", unique.join(", "));
}

fn is_request(message: &Value) -> bool {
    let one = |m: &Value| m.get("method").is_some() && m.get("id").is_some_and(|id| !id.is_null());
    match message {
        Value::Array(items) => items.iter().any(one),
        other => one(other),
    }
}

fn is_method(message: &Value, method: &str) -> bool {
    let one = |m: &Value| m.get("method").and_then(Value::as_str) == Some(method);
    match message {
        Value::Array(items) => items.iter().any(one),
        other => one(other),
    }
}

fn is_response(message: &Value) -> bool {
    message.get("method").is_none()
        && message.get("id").is_some()
        && (message.get("result").is_some() || message.get("error").is_some())
}

fn sleep_cancellable(cancel: &CancelToken, ms: u64) -> bool {
    !cancel.wait(Duration::from_millis(ms))
}

// ---------------------------------------------------------------------------------------------
// Streamable HTTP
// ---------------------------------------------------------------------------------------------

/// `StreamableHTTPClientTransport`.
pub struct StreamableHttpClientTransport {
    shared: Arc<Shared>,
    state: Arc<Mutex<StreamState>>,
}

#[derive(Default)]
struct StreamState {
    session_id: Option<String>,
    server_retry_ms: Option<u64>,
}

#[derive(Clone)]
struct SseOptions {
    resumption_token: Option<String>,
}

impl StreamableHttpClientTransport {
    /// `new StreamableHTTPClientTransport(new URL(url), opts)` and `start()`.
    pub fn start(
        url: &str,
        options: HttpTransportOptions,
        listener: TransportListener,
    ) -> Result<Self, String> {
        Ok(StreamableHttpClientTransport {
            shared: Arc::new(Shared::new(url, options, listener)?),
            state: Arc::new(Mutex::new(StreamState::default())),
        })
    }

    pub fn session_id(&self) -> Option<String> {
        relock(&self.state).session_id.clone()
    }

    pub fn set_protocol_version(&self, version: &str) {
        *relock(&self.shared.protocol_version) = Some(version.to_string());
    }

    /// The error the auth provider raised in the last failed exchange.
    pub fn take_auth_error(&self) -> Option<McpOAuthError> {
        relock(&self.shared.auth_error).take()
    }

    fn headers(&self) -> Result<Headers, HttpTransportError> {
        let mut headers = self.shared.common_headers()?;
        if let Some(session) = relock(&self.state).session_id.clone() {
            // The session id goes before the protocol version as in the SDK's object; the
            // configured headers still win.
            let configured: Vec<(String, String)> = headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            let mut ordered = Headers::new();
            for (k, v) in &configured {
                if k == "authorization" {
                    ordered.set(k.clone(), v.clone());
                }
            }
            ordered.set("mcp-session-id", session);
            for (k, v) in configured {
                if k != "authorization" {
                    ordered.set(k, v);
                }
            }
            headers = ordered;
        }
        Ok(headers)
    }

    /// `send(message)`.
    pub fn send(&self, message: &Value) -> Result<(), HttpTransportError> {
        let result = self.send_inner(message, false);
        if let Err(error) = &result {
            self.shared.error(error.message());
        }
        result
    }

    fn send_inner(&self, message: &Value, is_auth_retry: bool) -> Result<(), HttpTransportError> {
        let mut headers = self.headers()?;
        let handshake = is_method(message, "initialize");
        if handshake {
            headers.remove("mcp-session-id");
        }
        headers.set("content-type", "application/json");
        merge_accept(&mut headers, &["application/json", "text/event-stream"]);
        let body =
            serde_json::to_vec(message).map_err(|e| HttpTransportError::Other(e.to_string()))?;
        let mut request = Request::post(self.shared.url.clone(), body);
        request.headers = headers;
        let response = self.shared.send_request(request)?;
        if handshake && response.ok() {
            relock(&self.state).session_id = response
                .headers
                .get("mcp-session-id")
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if !response.ok() {
            let status = response.status;
            if status == 401 && self.shared.options.auth_provider.is_some() {
                let _ = body_text(response);
                if !is_auth_retry {
                    self.shared.on_unauthorized()?;
                    return self.send_inner(message, true);
                }
                return Err(HttpTransportError::sdk(
                    "CLIENT_HTTP_AUTHENTICATION",
                    Some(401),
                    "Server returned 401 after re-authentication",
                ));
            }
            let params = extract_www_authenticate_params(&response.headers);
            let text = body_text(response);
            if status == 403 && params.error.as_deref() == Some("insufficient_scope") {
                let error = McpOAuthError::InsufficientScope {
                    message: format!(
                        "Insufficient scope{}",
                        params
                            .error_description
                            .as_deref()
                            .map(|d| format!(": {d}"))
                            .unwrap_or_default()
                    ),
                    required_scope: params.scope,
                    resource_metadata_url: params.resource_metadata_url,
                };
                return Err(self.shared.escape(error));
            }
            return Err(HttpTransportError::sdk(
                "CLIENT_HTTP_NOT_IMPLEMENTED",
                Some(status),
                format!("Error POSTing to endpoint: {text}"),
            ));
        }
        if response.status == 202 {
            let _ = body_text(response);
            if is_method(message, "notifications/initialized") {
                let this = self.clone_handle();
                std::thread::spawn(move || {
                    if let Err(error) = this.start_or_auth_sse(
                        SseOptions {
                            resumption_token: None,
                        },
                        false,
                    ) {
                        this.shared.error(error.message());
                    }
                });
            }
            return Ok(());
        }
        if !is_request(message) {
            let _ = body_text(response);
            return Ok(());
        }
        let content_type = response.headers.get("content-type").map(str::to_string);
        match media_type_essence(content_type.as_deref()).as_deref() {
            Some("text/event-stream") => {
                self.handle_sse_stream(
                    response,
                    SseOptions {
                        resumption_token: None,
                    },
                    false,
                );
                Ok(())
            }
            Some("application/json") => {
                let text = body_text(response);
                let data: Value = serde_json::from_str(&text)
                    .map_err(|e| HttpTransportError::Other(e.to_string()))?;
                match data {
                    Value::Array(items) => items.into_iter().for_each(|m| self.shared.deliver(m)),
                    one => self.shared.deliver(one),
                }
                Ok(())
            }
            _ => {
                let _ = body_text(response);
                Err(HttpTransportError::sdk(
                    "CLIENT_HTTP_UNEXPECTED_CONTENT",
                    None,
                    format!(
                        "Unexpected content type: {}",
                        content_type.unwrap_or_else(|| "null".into())
                    ),
                ))
            }
        }
    }

    fn clone_handle(&self) -> StreamableHttpClientTransport {
        StreamableHttpClientTransport {
            shared: self.shared.clone(),
            state: self.state.clone(),
        }
    }

    /// `_startOrAuthSse`: the standalone GET stream.
    fn start_or_auth_sse(
        &self,
        options: SseOptions,
        is_auth_retry: bool,
    ) -> Result<(), HttpTransportError> {
        let mut headers = self.headers()?;
        merge_accept(&mut headers, &["text/event-stream"]);
        if let Some(token) = &options.resumption_token {
            headers.set("last-event-id", token.clone());
        }
        let mut request = Request::get(self.shared.url.clone());
        request.headers = headers;
        let response = self.shared.send_request(request)?;
        if !response.ok() {
            let status = response.status;
            let status_text = response.status_text.clone();
            if status == 401 && self.shared.options.auth_provider.is_some() {
                let _ = body_text(response);
                if !is_auth_retry {
                    self.shared.on_unauthorized()?;
                    return self.start_or_auth_sse(options, true);
                }
                return Err(HttpTransportError::sdk(
                    "CLIENT_HTTP_AUTHENTICATION",
                    Some(401),
                    "Server returned 401 after re-authentication",
                ));
            }
            let _ = body_text(response);
            if status == 405 {
                return Ok(());
            }
            return Err(HttpTransportError::sdk(
                "CLIENT_HTTP_FAILED_TO_OPEN_STREAM",
                Some(status),
                format!("Failed to open SSE stream: {status_text}"),
            ));
        }
        self.handle_sse_stream(response, options, true);
        Ok(())
    }

    fn reconnect_delay(&self, attempt: u32) -> u64 {
        if let Some(ms) = relock(&self.state).server_retry_ms {
            return ms;
        }
        let o = self.shared.options.reconnection.unwrap_or_default();
        let delay = o.initial_reconnection_delay_ms as f64
            * o.reconnection_delay_grow_factor.powi(attempt as i32);
        (delay as u64).min(o.max_reconnection_delay_ms)
    }

    /// `_scheduleReconnection` (runs on the stream's thread).
    fn schedule_reconnection(&self, options: SseOptions, attempt: u32) {
        let max = self
            .shared
            .options
            .reconnection
            .unwrap_or_default()
            .max_retries;
        if attempt >= max {
            self.shared
                .error(format!("Maximum reconnection attempts ({max}) exceeded."));
            return;
        }
        let delay = self.reconnect_delay(attempt);
        if !sleep_cancellable(&self.shared.abort, delay) {
            return;
        }
        if let Err(error) = self.start_or_auth_sse(options.clone(), false) {
            if self.shared.abort.is_cancelled() {
                return;
            }
            self.shared.error(format!(
                "Failed to reconnect SSE stream: {}",
                error.message()
            ));
            self.schedule_reconnection(options, attempt + 1);
        }
    }

    /// `_handleSseStream`: reads the stream on its own thread.
    fn handle_sse_stream(&self, response: Response, options: SseOptions, reconnectable: bool) {
        let this = self.clone_handle();
        std::thread::spawn(move || {
            let mut stream = SseStream::new(response.body);
            let mut last_event_id = options.resumption_token.clone();
            let mut priming = false;
            let mut received_response = false;
            let ended_with_error = loop {
                match stream.next(&this.shared.abort) {
                    Ok(Some(event)) => {
                        if let Some(retry) = event.retry {
                            relock(&this.state).server_retry_ms = Some(retry);
                        }
                        if let Some(id) = event.id.clone().filter(|id| !id.is_empty()) {
                            last_event_id = Some(id);
                            priming = true;
                        }
                        if event.data.is_empty() {
                            continue;
                        }
                        if event.event.as_deref().is_none_or(|e| e == "message") {
                            match serde_json::from_str::<Value>(&event.data) {
                                Ok(message) => {
                                    if is_response(&message) {
                                        received_response = true;
                                    }
                                    this.shared.deliver(message);
                                }
                                Err(error) => this.shared.error(error.to_string()),
                            }
                        }
                    }
                    Ok(None) => break None,
                    Err(error) => break Some(error.to_string()),
                }
            };
            if this.shared.abort.is_cancelled() {
                return;
            }
            if let Some(error) = ended_with_error {
                this.shared
                    .error(format!("SSE stream disconnected: {error}"));
            }
            if (reconnectable || priming) && !received_response {
                this.schedule_reconnection(
                    SseOptions {
                        resumption_token: last_event_id,
                    },
                    0,
                );
            }
        });
    }

    /// `terminateSession()`: DELETE with the session id.
    pub fn terminate_session(&self) -> Result<(), HttpTransportError> {
        if relock(&self.state).session_id.is_none() {
            return Ok(());
        }
        let result = (|| {
            let mut headers = self.headers()?;
            headers.set_if_absent("accept", "*/*");
            let mut request = Request::new("DELETE", self.shared.url.clone());
            request.headers = headers;
            let response = self.shared.send_request(request)?;
            let (status, status_text) = (response.status, response.status_text.clone());
            let ok = response.ok();
            let _ = body_text(response);
            if !ok && status != 405 {
                return Err(HttpTransportError::sdk(
                    "CLIENT_HTTP_FAILED_TO_TERMINATE_SESSION",
                    Some(status),
                    format!("Failed to terminate session: {status_text}"),
                ));
            }
            relock(&self.state).session_id = None;
            Ok(())
        })();
        if let Err(error) = &result {
            self.shared.error(error.message());
        }
        result
    }

    /// `close()`: stops every stream and reconnection; `onclose` once.
    pub fn close(&self) {
        self.shared.close();
    }
}

// ---------------------------------------------------------------------------------------------
// HTTP with server-sent events (the deprecated transport)
// ---------------------------------------------------------------------------------------------

/// `SSEClientTransport`.
pub struct SseClientTransport {
    shared: Arc<Shared>,
    endpoint: Mutex<Option<Url>>,
}

impl SseClientTransport {
    /// `new SSEClientTransport(new URL(url), opts)` and `start()`: opens the stream and waits
    /// for the `endpoint` event (at most `timeout`).
    pub fn start(
        url: &str,
        options: HttpTransportOptions,
        listener: TransportListener,
        timeout: Duration,
    ) -> Result<Self, HttpTransportError> {
        let shared =
            Arc::new(Shared::new(url, options, listener).map_err(HttpTransportError::Other)?);
        let transport = SseClientTransport {
            shared,
            endpoint: Mutex::new(None),
        };
        let endpoint = transport.open(false, timeout)?;
        *relock(&transport.endpoint) = Some(endpoint);
        Ok(transport)
    }

    pub fn set_protocol_version(&self, version: &str) {
        *relock(&self.shared.protocol_version) = Some(version.to_string());
    }

    pub fn take_auth_error(&self) -> Option<McpOAuthError> {
        relock(&self.shared.auth_error).take()
    }

    fn open(&self, is_auth_retry: bool, timeout: Duration) -> Result<Url, HttpTransportError> {
        let mut headers = self.shared.common_headers()?;
        headers.set("accept", "text/event-stream");
        let mut request = Request::get(self.shared.url.clone());
        request.headers = headers;
        let sent = self.shared.send_request(request);
        let response = sent.map_err(stream_open_error)?;
        if response.status != 200 {
            let status = response.status;
            let _ = body_text(response);
            if status == 401 && self.shared.options.auth_provider.is_some() {
                if is_auth_retry {
                    return Err(HttpTransportError::Unauthorized);
                }
                self.shared.on_unauthorized()?;
                return self.open(true, timeout);
            }
            return Err(HttpTransportError::Sse {
                code: Some(status),
                message: format!("Non-200 status code ({status})"),
            });
        }
        let (found_tx, found_rx) = zc_rt::mailbox::<Result<Url, HttpTransportError>>();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let mut stream = SseStream::new(response.body);
            let mut found = Some(found_tx);
            loop {
                match stream.next(&shared.abort) {
                    Ok(Some(event)) => {
                        match event.event.as_deref() {
                            Some("endpoint") => {
                                let resolved = Url::parse_with_base(&event.data, Some(&shared.url))
                                .map_err(|e| HttpTransportError::Other(format!("Invalid URL: {}", address_for_message(e.input()))))
                                .and_then(|endpoint| {
                                    if endpoint.origin() == shared.url.origin() {
                                        Ok(endpoint)
                                    } else {
                                        Err(HttpTransportError::Other(format!(
                                            "Endpoint origin does not match connection origin: {}",
                                            endpoint.origin()
                                        )))
                                    }
                                });
                                let failed = resolved.is_err();
                                if let Some(tx) = found.take() {
                                    let _ = tx.send(resolved);
                                }
                                if failed {
                                    shared.close();
                                    return;
                                }
                            }
                            None | Some("message") => {
                                match serde_json::from_str::<Value>(&event.data) {
                                    Ok(message) => shared.deliver(message),
                                    Err(error) => shared.error(error.to_string()),
                                }
                            }
                            Some(_) => {}
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        if !shared.abort.is_cancelled() {
                            shared.error(format!("SSE error: {error}"));
                        }
                        break;
                    }
                }
            }
            if let Some(tx) = found.take() {
                let _ = tx.send(Err(HttpTransportError::Sse {
                    code: None,
                    message: "the stream ended before the endpoint event".into(),
                }));
            }
            shared.close();
        });
        match found_rx.recv_timeout(timeout, &self.shared.abort) {
            Ok(Some(result)) => result,
            _ => {
                self.shared.close();
                Err(HttpTransportError::Other(
                    "SSE endpoint event not received in time".into(),
                ))
            }
        }
    }

    /// `send(message)`.
    pub fn send(&self, message: &Value) -> Result<(), HttpTransportError> {
        let result = self.send_inner(message, false);
        if let Err(error) = &result {
            self.shared.error(error.message());
        }
        result
    }

    fn send_inner(&self, message: &Value, is_auth_retry: bool) -> Result<(), HttpTransportError> {
        let Some(endpoint) = relock(&self.endpoint).clone() else {
            return Err(HttpTransportError::sdk(
                "NOT_CONNECTED",
                None,
                "Not connected",
            ));
        };
        let mut headers = self.shared.common_headers()?;
        headers.set("content-type", "application/json");
        headers.set_if_absent("accept", "*/*");
        let body =
            serde_json::to_vec(message).map_err(|e| HttpTransportError::Other(e.to_string()))?;
        let mut request = Request::post(endpoint, body);
        request.headers = headers;
        let response = self.shared.send_request(request)?;
        if !response.ok() {
            let status = response.status;
            let text = body_text(response);
            if status == 401 && self.shared.options.auth_provider.is_some() {
                if !is_auth_retry {
                    self.shared.on_unauthorized()?;
                    return self.send_inner(message, true);
                }
                return Err(HttpTransportError::sdk(
                    "CLIENT_HTTP_AUTHENTICATION",
                    Some(401),
                    "Server returned 401 after re-authentication",
                ));
            }
            return Err(HttpTransportError::Other(format!(
                "Error POSTing to endpoint (HTTP {status}): {text}"
            )));
        }
        let _ = body_text(response);
        Ok(())
    }

    pub fn close(&self) {
        self.shared.close();
    }
}

/// What no listener without `unsafe` can play: the texts by hand.
#[cfg(test)]
mod end_tests {
    use super::*;
    use std::io::ErrorKind;
    use zc_net::error::Phase;

    #[test]
    fn a_reset_at_once_asked_straight_is_told_as_in_the_rows() {
        let met = Some((Phase::Request, "127.0.0.1:TARGET"));
        let cause = stream_end(ErrorKind::ConnectionReset, met).expect("a cause");
        let mut seen = 0;
        for line in include_str!("../../../../lanes/t23/mcp_reset_node_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            if row["mode"] != "reset at once" || !case.ends_with("straight") {
                continue;
            }
            seen += 1;
            let ours = if row["type"] == "sse" {
                format!("SSE error: TypeError: fetch failed: {cause}")
            } else {
                let bare = NetError::Io(ErrorKind::ConnectionReset.into());
                HttpTransportError::from(NetworkFetchError::Net(bare)).message()
            };
            assert_eq!(
                Some(ours.as_str()),
                row["ends"][0]["message"].as_str(),
                "{case} {}",
                row["type"]
            );
        }
        assert_eq!(seen, 4);
    }

    #[test]
    fn a_reset_without_a_mark_names_no_cause() {
        assert_eq!(stream_end(ErrorKind::ConnectionReset, None), None);
        let bare = NetError::Io(ErrorKind::ConnectionReset.into());
        let error = stream_open_error(NetworkFetchError::Net(bare));
        assert_eq!(error.message(), "SSE error: TypeError: fetch failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use zc_net::error::NetResult;
    use zc_net::server::{IncomingRequest, ResponseWriter, Server};

    const PROBE: &str = include_str!("../../../../lanes/t22/sdk_http_probe.out");

    fn row(kind: &str, name: &str) -> Value {
        let prefix = format!("{kind}\t{name}\t");
        let line = PROBE
            .lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap_or_else(|| panic!("row {prefix:?}"));
        serde_json::from_str(&line[prefix.len()..]).expect("JSON row")
    }

    /// A request as the probe recorded it: method, url, the headers outside the runtime's own
    /// (as a sorted map), body.
    #[derive(Debug, Clone, PartialEq)]
    struct Seen {
        method: String,
        url: String,
        headers: BTreeMap<String, String>,
        body: String,
    }

    fn seen_of(rows: &Value) -> Vec<Seen> {
        rows.as_array()
            .expect("array")
            .iter()
            .map(|r| Seen {
                method: r["method"].as_str().unwrap_or_default().into(),
                url: r["url"].as_str().unwrap_or_default().into(),
                headers: r["headers"]
                    .as_object()
                    .expect("headers")
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                    .collect(),
                body: r["body"].as_str().unwrap_or_default().into(),
            })
            .collect()
    }

    type Script = Arc<
        dyn Fn(&Seen, &mut ResponseWriter<'_>, &Arc<Mutex<Vec<String>>>) -> NetResult<()>
            + Send
            + Sync,
    >;

    struct TestServer {
        base: String,
        seen: Arc<Mutex<Vec<Seen>>>,
        cancel: CancelToken,
        script: Arc<Mutex<Script>>,
    }

    impl TestServer {
        fn start() -> TestServer {
            let server = Server::bind(("127.0.0.1", 0)).expect("bind");
            let base = format!("http://127.0.0.1:{}", server.local_addr().port());
            let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
            let noop: Script = Arc::new(|_, w, _| {
                w.status(500);
                w.send(b"")
            });
            let script = Arc::new(Mutex::new(noop));
            let pushes: Arc<Mutex<Vec<String>>> = Arc::default();
            let cancel = CancelToken::new();
            let (s, sc, p) = (seen.clone(), script.clone(), pushes.clone());
            let skip = [
                "host",
                "connection",
                "user-agent",
                "accept-encoding",
                "accept-language",
                "sec-fetch-mode",
                "content-length",
            ];
            let handler = move |req: &mut IncomingRequest<'_>, w: &mut ResponseWriter<'_>| {
                let body = String::from_utf8_lossy(&req.read_body_all()?).into_owned();
                let headers = req
                    .headers
                    .iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
                    .filter(|(k, _)| !skip.contains(&k.as_str()))
                    .collect();
                let one = Seen {
                    method: req.method.clone(),
                    url: req.target.clone(),
                    headers,
                    body,
                };
                relock(&s).push(one.clone());
                let script = relock(&sc).clone();
                script(&one, w, &p)
            };
            let c = cancel.clone();
            std::thread::spawn(move || {
                let _ = server.serve(handler, &c);
            });
            TestServer {
                base,
                seen,
                cancel,
                script,
            }
        }

        fn script(&self, script: Script) {
            *relock(&self.script) = script;
        }

        fn take(&self) -> Vec<Seen> {
            std::mem::take(&mut *relock(&self.seen))
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.cancel.cancel(CancelReason::Shutdown);
        }
    }

    fn json_reply(
        w: &mut ResponseWriter<'_>,
        status: u16,
        value: &Value,
        extra: &[(&str, &str)],
    ) -> NetResult<()> {
        w.status(status);
        w.header("content-type", "application/json");
        for (k, v) in extra {
            w.header(k, v);
        }
        w.send(serde_json::to_vec(value).unwrap_or_default())
    }

    fn init() -> Value {
        serde_json::json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "polybius", "version": "0.1.0"}}})
    }

    fn init_result() -> Value {
        serde_json::json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "probe", "version": "1"}}})
    }

    type Recorded = (
        TransportListener,
        Arc<Mutex<Vec<Value>>>,
        Arc<Mutex<Vec<String>>>,
    );

    fn recorder() -> Recorded {
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let errs: Arc<Mutex<Vec<String>>> = Arc::default();
        let (g, e) = (got.clone(), errs.clone());
        let listener: TransportListener = Arc::new(move |event| match event {
            TransportEvent::Message(m) => relock(&g).push(m),
            TransportEvent::Error(text) => relock(&e).push(text),
            TransportEvent::Closed => relock(&g).push(Value::from("closed")),
        });
        (listener, got, errs)
    }

    fn extra() -> HttpTransportOptions {
        HttpTransportOptions {
            headers: vec![("x-extra".into(), "1".into())],
            ..Default::default()
        }
    }

    #[test]
    fn streamable_http_matches_rows_a() {
        let server = TestServer::start();
        let gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let g = gets.clone();
        server.script(Arc::new(move |req, w, _| {
            if req.method == "POST" {
                let msg: Value = serde_json::from_str(&req.body).unwrap_or_default();
                return match msg["method"].as_str() {
                    Some("initialize") => json_reply(w, 200, &init_result(), &[("mcp-session-id", "sess-1")]),
                    Some("notifications/initialized") => {
                        w.status(202);
                        w.send(b"")
                    }
                    Some("tools/list") => {
                        w.status(200);
                        w.header("content-type", "text/event-stream");
                        let result = serde_json::json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}});
                        w.send(format!("id: p1\ndata: {result}\n\n"))
                    }
                    _ => json_reply(w, 200, &serde_json::json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"content": [{"type": "text", "text": "hi"}]}}), &[]),
                };
            }
            if req.method == "GET" {
                if g.fetch_add(1, Ordering::SeqCst) == 0 {
                    w.status(200);
                    w.header("content-type", "text/event-stream");
                    return w.send("retry: 20\nid: e1\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n");
                }
                w.status(405);
                return w.send(b"");
            }
            w.status(200);
            w.send(b"")
        }));
        let (listener, got, errs) = recorder();
        let t = StreamableHttpClientTransport::start(
            &format!("{}/mcp", server.base),
            extra(),
            listener,
        )
        .expect("start");
        t.send(&init()).expect("initialize");
        assert_eq!(server.take(), seen_of(&row("A", "initialize")));
        assert_eq!(t.session_id().as_deref(), row("A", "session id").as_str());
        t.set_protocol_version("2025-11-25");
        t.send(&serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .expect("initialized");
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(
            server.take(),
            seen_of(&row("A", "initialized + standalone + reconnect"))
        );
        t.send(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
            .expect("list");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(server.take(), seen_of(&row("A", "tools/list")));
        t.send(&serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "hi"}}})).expect("call");
        assert_eq!(server.take(), seen_of(&row("A", "tools/call")));
        t.terminate_session().expect("delete");
        assert_eq!(server.take(), seen_of(&row("A", "delete")));
        assert_eq!(t.session_id(), None);
        t.close();
        assert_eq!(Value::Array(relock(&got).clone()), row("A", "messages"));
        assert_eq!(Value::from(relock(&errs).clone()), row("A", "errors"));
    }

    struct FakeProvider {
        token: Mutex<Option<String>>,
        next: Option<String>,
        fail: Option<McpOAuthError>,
        calls: Mutex<Vec<String>>,
    }

    impl McpAuthProvider for FakeProvider {
        fn token(&self, _: &CancelToken) -> Result<Option<String>, McpOAuthError> {
            let t = relock(&self.token).clone();
            relock(&self.calls).push(match &t {
                Some(t) => format!("token {t}"),
                None => "token".into(),
            });
            Ok(t)
        }
        fn on_unauthorized(&self, _: &CancelToken) -> Result<(), McpOAuthError> {
            relock(&self.calls).push("onUnauthorized".into());
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            if let Some(next) = &self.next {
                *relock(&self.token) = Some(next.clone());
            }
            Ok(())
        }
    }

    fn run_b(
        server: &TestServer,
        answers: Vec<u16>,
        provider: Option<Arc<FakeProvider>>,
    ) -> (
        Result<(), HttpTransportError>,
        Vec<String>,
        Vec<Option<String>>,
    ) {
        let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let www = "Bearer resource_metadata=\"http://127.0.0.1:1/.well-known/oauth-protected-resource\", scope=\"a b\"";
        server.script(Arc::new(move |_, w, _| {
            let i = n.fetch_add(1, Ordering::SeqCst);
            match answers[i.min(answers.len() - 1)] {
                401 => {
                    w.status(401);
                    w.header("www-authenticate", www);
                    w.send("nope")
                }
                500 => {
                    w.status(500);
                    w.header("content-type", "text/plain");
                    w.send("boom")
                }
                299 => {
                    w.status(200);
                    w.header("content-type", "text/html");
                    w.send("<p>")
                }
                _ => json_reply(w, 200, &init_result(), &[("mcp-session-id", "sess-b")]),
            }
        }));
        let (listener, _, _) = recorder();
        let options = HttpTransportOptions {
            auth_provider: provider.clone().map(|p| p as Arc<dyn McpAuthProvider>),
            ..Default::default()
        };
        let t = StreamableHttpClientTransport::start(
            &format!("{}/mcp", server.base),
            options,
            listener,
        )
        .expect("start");
        let result = t.send(&init());
        t.close();
        let calls = provider
            .map(|p| relock(&p.calls).clone())
            .unwrap_or_default();
        let auth = server
            .take()
            .into_iter()
            .map(|s| s.headers.get("authorization").cloned())
            .collect();
        (result, calls, auth)
    }

    fn strings(v: &Value) -> Vec<String> {
        v.as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().unwrap_or_default().to_string())
            .collect()
    }

    fn opt_strings(v: &Value) -> Vec<Option<String>> {
        v.as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().map(str::to_string))
            .collect()
    }

    fn error_row(result: &Result<(), HttpTransportError>) -> Value {
        match result {
            Ok(()) => Value::from("ok"),
            Err(e) => serde_json::json!({"error": e.message(), "code": e.code()}),
        }
    }

    fn without_name(v: Value) -> Value {
        match v {
            Value::Object(mut m) => {
                m.remove("name");
                Value::Object(m)
            }
            other => other,
        }
    }

    #[test]
    fn the_401_paths_match_rows_b() {
        let server = TestServer::start();
        let p = Arc::new(FakeProvider {
            token: Mutex::new(Some("tok-1".into())),
            next: Some("tok-2".into()),
            fail: None,
            calls: Mutex::default(),
        });
        let (result, calls, auth) = run_b(&server, vec![401, 200], Some(p));
        assert_eq!(error_row(&result), row("B", "refresh then ok result"));
        // The probe's provider also printed the status and URL of the context (not passed here).
        let expected: Vec<String> = strings(&row("B", "refresh then ok provider calls"))
            .into_iter()
            .map(|c| {
                if c.starts_with("onUnauthorized") {
                    "onUnauthorized".into()
                } else {
                    c
                }
            })
            .collect();
        assert_eq!(calls, expected);
        assert_eq!(auth, opt_strings(&row("B", "refresh then ok requests")));

        let p = Arc::new(FakeProvider {
            token: Mutex::new(Some("t".into())),
            next: None,
            fail: None,
            calls: Mutex::default(),
        });
        let (result, calls, auth) = run_b(&server, vec![401, 401], Some(p));
        assert_eq!(
            error_row(&result),
            without_name(row("B", "401 twice result"))
        );
        let expected: Vec<String> = strings(&row("B", "401 twice provider calls"))
            .into_iter()
            .map(|c| if c == "token" { "token t".into() } else { c })
            .collect();
        assert_eq!(calls, expected);
        assert_eq!(auth, opt_strings(&row("B", "401 twice requests")));

        let p = Arc::new(FakeProvider {
            token: Mutex::new(None),
            next: None,
            fail: Some(McpOAuthError::other("needs interactive")),
            calls: Mutex::default(),
        });
        let (listener, _, _) = recorder();
        let (result, calls, auth) = run_b(&server, vec![401], Some(p));
        drop(listener);
        assert_eq!(
            error_row(&result),
            without_name(row("B", "provider throws result"))
        );
        assert!(matches!(result, Err(HttpTransportError::Auth(_))));
        assert_eq!(calls, strings(&row("B", "provider throws provider calls")));
        assert_eq!(auth, opt_strings(&row("B", "provider throws requests")));

        for (name, answers) in [
            ("no provider", vec![401]),
            ("500", vec![500]),
            ("bad content type", vec![299]),
        ] {
            let (result, calls, auth) = run_b(&server, answers, None);
            assert_eq!(
                error_row(&result),
                without_name(row("B", &format!("{name} result"))),
                "{name}"
            );
            assert!(calls.is_empty());
            assert_eq!(auth, opt_strings(&row("B", &format!("{name} requests"))));
        }
    }

    #[test]
    fn insufficient_scope_is_the_oauth_error() {
        let server = TestServer::start();
        server.script(Arc::new(|_, w, _| {
            w.status(403);
            w.header("www-authenticate", "Bearer error=\"insufficient_scope\", scope=\"a b c\", resource_metadata=\"http://127.0.0.1:1/prm\"");
            w.send("")
        }));
        let (listener, _, _) = recorder();
        let t = StreamableHttpClientTransport::start(
            &format!("{}/mcp", server.base),
            HttpTransportOptions::default(),
            listener,
        )
        .expect("start");
        let error = t.send(&init()).expect_err("403");
        match error {
            HttpTransportError::Auth(McpOAuthError::InsufficientScope {
                required_scope,
                resource_metadata_url,
                ..
            }) => {
                assert_eq!(required_scope.as_deref(), Some("a b c"));
                assert_eq!(
                    resource_metadata_url.as_deref(),
                    Some("http://127.0.0.1:1/prm")
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(t.take_auth_error().is_some());
    }

    /// The address of the configuration and the one a server sends; the leaks of both come in one
    /// failure, and the texts themselves are never shown.
    #[test]
    fn no_refusal_of_an_address_names_a_password_or_a_query() {
        const BAD: &str = "http://invented-user:invented-password@h.test:port/m?key=invented-query";
        let server = TestServer::start();
        server.script(Arc::new(|_, w, _| {
            w.status(200);
            w.header("content-type", "text/event-stream");
            w.start_stream()?;
            w.write_chunk(format!("event: endpoint\ndata: {BAD}\n\n").as_bytes())?;
            w.finish()
        }));
        let mut leaks = Vec::new();
        for (case, url) in [
            ("the configured address", BAD.to_string()),
            ("the server's endpoint", format!("{}/sse", server.base)),
        ] {
            let (listener, _, _) = recorder();
            let limit = Duration::from_secs(5);
            let Err(error) = SseClientTransport::start(&url, extra(), listener, limit) else {
                panic!("{case}: not refused");
            };
            let text = format!("{error:?}");
            if !text.contains("Invalid URL: http://h.test:port/m?...") {
                leaks.push(format!("{case}: the text does not name the cut address"));
            }
            for (word, what) in [
                ("invented-user", "the user name"),
                ("invented-password", "the password"),
                ("invented-query", "the content of the query"),
            ] {
                if text.contains(word) {
                    leaks.push(format!("{case}: the text holds {what}"));
                }
            }
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }

    #[test]
    fn the_sse_transport_matches_rows_c() {
        let server = TestServer::start();
        // The stream stays open: the handler writes the endpoint, then every pushed line.
        server.script(Arc::new(|req, w, pushes| {
            if req.method == "GET" {
                w.status(200);
                w.header("content-type", "text/event-stream");
                w.start_stream()?;
                w.write_chunk(b"event: endpoint\ndata: /messages?sid=abc\n\n")?;
                for _ in 0..200 {
                    let lines: Vec<String> = std::mem::take(&mut *relock(pushes));
                    for line in lines {
                        w.write_chunk(line.as_bytes())?;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                return w.finish();
            }
            let msg: Value = serde_json::from_str(&req.body).unwrap_or_default();
            if !msg["id"].is_null() {
                let result = if msg["method"] == "initialize" {
                    init_result()["result"].clone()
                } else {
                    serde_json::json!({"ok": true})
                };
                relock(pushes).push(format!(
                    "data: {}\n\n",
                    serde_json::json!({"jsonrpc": "2.0", "id": msg["id"], "result": result})
                ));
            }
            w.status(202);
            w.send("Accepted")
        }));
        let (listener, got, errs) = recorder();
        let t = SseClientTransport::start(
            &format!("{}/sse", server.base),
            extra(),
            listener,
            Duration::from_secs(5),
        )
        .expect("start");
        assert_eq!(server.take(), seen_of(&row("C", "start")));
        t.send(&init()).expect("initialize");
        t.set_protocol_version("2025-11-25");
        t.send(&serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .expect("initialized");
        t.send(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
            .expect("list");
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(server.take(), seen_of(&row("C", "posts")));
        t.close();
        assert_eq!(Value::Array(relock(&got).clone()), row("C", "messages"));
        assert_eq!(Value::from(relock(&errs).clone()), row("C", "errors"));

        server.script(Arc::new(|_, w, _| {
            w.status(200);
            w.header("content-type", "text/event-stream");
            w.send("event: endpoint\ndata: http://127.0.0.2:1/x\n\n")
        }));
        let (listener, _, _) = recorder();
        let e = SseClientTransport::start(
            &format!("{}/sse", server.base),
            HttpTransportOptions::default(),
            listener,
            Duration::from_secs(5),
        )
        .err()
        .expect("foreign");
        assert_eq!(Value::from(e.message()), row("C", "foreign endpoint"));

        server.script(Arc::new(|_, w, _| {
            w.status(401);
            w.send(b"")
        }));
        let (listener, _, _) = recorder();
        let e = SseClientTransport::start(
            &format!("{}/sse", server.base),
            HttpTransportOptions::default(),
            listener,
            Duration::from_secs(5),
        )
        .err()
        .expect("401");
        assert_eq!(serde_json::json!([e.message(), 401]), row("C", "401 start"));
        assert_eq!(e.code().as_deref(), Some("401"));
    }

    #[test]
    fn www_authenticate_parameters() {
        let mut h = Headers::new();
        h.set("www-authenticate", "Bearer resource_metadata=\"http://x/prm\", scope=a, error=\"insufficient_scope\", error_description=\"more\"");
        assert_eq!(
            extract_www_authenticate_params(&h),
            WwwAuthenticateParams {
                resource_metadata_url: Some("http://x/prm".into()),
                scope: Some("a".into()),
                error: Some("insufficient_scope".into()),
                error_description: Some("more".into()),
            }
        );
        h.set("www-authenticate", "Basic realm=x");
        assert_eq!(
            extract_www_authenticate_params(&h),
            WwwAuthenticateParams::default()
        );
    }
}
