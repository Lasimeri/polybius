//! A small blocking HTTP/1.1 server for loopback use: OAuth callbacks, the mock provider,
//! webhooks, and the WebSocket upgrade of `ws.rs`.
//!
//! Replaces the `node:http` servers and the `hono` app of `packages/server`. One thread per
//! connection (started through `zc_rt::registry`), keep-alive, request body limits, and
//! streaming responses: chunked bodies and server-sent events.
//!
//! The handler sees the request through [`IncomingRequest`] (head, streamed or buffered body)
//! and answers through [`ResponseWriter`]. Cancelling the token given to [`Server::serve`]
//! stops accepting, shuts every open connection down and joins the connection threads; a handler
//! that blocks on something else must watch [`IncomingRequest::cancel`].
//!
//! Differences from Node: `Expect: 100-continue` is always answered at once (as Node does
//! without a `checkContinue` listener), HTTP/1.0 clients get `Connection: close`, request
//! `Transfer-Encoding` other than plain `chunked` is answered with `501`, and a request with both
//! `Transfer-Encoding` and `Content-Length` is refused with `400` (request smuggling).

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::AsRawFd;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zc_json::date::{civil_from_days, weekday};
use zc_rt::CancelToken;
use zc_rt::registry::{self, Handle};

use crate::error::{NetError, NetResult, Phase};
use crate::headers::{Headers, is_valid_name, is_valid_value};
use crate::url::search_params;

// ---------------------------------------------------------------------------------------------
// Limits
// ---------------------------------------------------------------------------------------------

/// Resource limits of a [`Server`].
#[derive(Debug, Clone)]
pub struct ServerLimits {
    /// The request line and headers together; more is answered with `431`.
    pub max_header_bytes: usize,
    /// The number of header fields; more is answered with `431`.
    pub max_header_count: usize,
    /// The request body; a larger `Content-Length` is answered with `413` before the handler
    /// runs, a chunked body that grows past it fails the handler's read with
    /// [`NetError::TooLarge`] (answered with `413`).
    pub max_body_bytes: usize,
    /// Connections served at once; further ones are answered with `503`.
    pub max_connections: usize,
    /// From the first byte of a request head to its end; slower is answered with `408`.
    pub header_timeout: Duration,
    /// How long a keep-alive connection may wait for its next request.
    pub idle_timeout: Duration,
    /// How long a read of the request body may wait for a byte.
    pub body_timeout: Duration,
    /// How long a write may block (a client that does not read).
    pub write_timeout: Duration,
}

impl Default for ServerLimits {
    fn default() -> Self {
        ServerLimits {
            max_header_bytes: 64 * 1024,
            max_header_count: 100,
            max_body_bytes: 10 * 1024 * 1024,
            max_connections: 256,
            header_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(15),
            body_timeout: Duration::from_secs(30),
            write_timeout: Duration::from_secs(30),
        }
    }
}

/// How much of an unread request body is read and thrown away to keep a connection alive.
const DRAIN_LIMIT: u64 = 64 * 1024;
/// The longest chunk-size line or trailer line accepted.
const MAX_LINE: usize = 8 * 1024;
/// The most trailer bytes accepted after the last chunk.
const MAX_TRAILER_BYTES: usize = 16 * 1024;

// ---------------------------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------------------------

/// What answers requests. A closure `Fn(&mut IncomingRequest, &mut ResponseWriter) ->
/// NetResult<()>` is a handler.
///
/// Returning `Err` before anything was sent answers `500` (`413` for [`NetError::TooLarge`],
/// `400` for [`NetError::Protocol`], `408` for a timeout); returning `Err` after the head went
/// out closes the connection. Returning `Ok` without having answered is a `500`.
pub trait Handler: Send + Sync + 'static {
    /// Handles one request.
    fn handle(
        &self,
        request: &mut IncomingRequest<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> NetResult<()>;
}

impl<F> Handler for F
where
    F: Fn(&mut IncomingRequest<'_>, &mut ResponseWriter<'_>) -> NetResult<()>
        + Send
        + Sync
        + 'static,
{
    fn handle(
        &self,
        request: &mut IncomingRequest<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> NetResult<()> {
        self(request, response)
    }
}

// ---------------------------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------------------------

/// A bound listening socket. [`Server::serve`] runs it.
#[derive(Debug)]
pub struct Server {
    listener: TcpListener,
    addr: SocketAddr,
    limits: ServerLimits,
}

fn shutdown_listener(listener: &TcpListener) {
    // SAFETY: the descriptor belongs to `listener`, which the caller keeps alive for the whole
    // call; `shutdown` only reads its argument values and touches no memory of ours. On Linux it
    // wakes a thread blocked in `accept` on the same socket, which then fails with EINVAL.
    unsafe {
        libc::shutdown(listener.as_raw_fd(), libc::SHUT_RDWR);
    }
}

/// Counts a live connection for as long as it exists.
struct LiveGuard(Arc<AtomicUsize>);

impl LiveGuard {
    fn new(counter: &Arc<AtomicUsize>) -> LiveGuard {
        counter.fetch_add(1, Ordering::SeqCst);
        LiveGuard(Arc::clone(counter))
    }
}

impl Drop for LiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Server {
    /// Binds a listening socket. Use `127.0.0.1:0` for a free loopback port and read it back
    /// with [`Server::local_addr`].
    pub fn bind(addr: impl ToSocketAddrs) -> NetResult<Server> {
        let listener = TcpListener::bind(addr)?;
        let addr = listener.local_addr()?;
        Ok(Server {
            listener,
            addr,
            limits: ServerLimits::default(),
        })
    }

    /// The address the socket is bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Replaces the limits (default: [`ServerLimits::default`]).
    pub fn with_limits(mut self, limits: ServerLimits) -> Server {
        self.limits = limits;
        self
    }

    /// Accepts connections until `cancel` fires, one thread per connection. Returns
    /// `Err(Cancelled)` after the listener is closed and every connection thread has ended; any
    /// other error means the listening socket itself failed.
    pub fn serve<H: Handler>(self, handler: H, cancel: &CancelToken) -> NetResult<()> {
        let Server {
            listener, limits, ..
        } = self;
        let handler: Arc<dyn Handler> = Arc::new(handler);
        let limits = Arc::new(limits);
        let waker = listener.try_clone()?;
        let _wake = cancel.on_cancel(move |_| shutdown_listener(&waker));
        let live = Arc::new(AtomicUsize::new(0));
        let mut handles: Vec<Handle<()>> = Vec::new();
        let mut serial = 0u64;
        let outcome = loop {
            if let Some(reason) = cancel.reason() {
                break Err(NetError::Cancelled(reason));
            }
            let (stream, peer) = match listener.accept() {
                Ok(accepted) => accepted,
                Err(err) => {
                    if let Some(reason) = cancel.reason() {
                        break Err(NetError::Cancelled(reason));
                    }
                    if let Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM) =
                        err.raw_os_error()
                    {
                        cancel.wait(Duration::from_millis(50));
                        continue;
                    }
                    match err.kind() {
                        io::ErrorKind::Interrupted
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset => continue,
                        _ => break Err(NetError::Io(err)),
                    }
                }
            };
            if live.load(Ordering::SeqCst) >= limits.max_connections {
                reject_busy(stream);
                continue;
            }
            handles.retain(|handle| !handle.is_finished());
            serial += 1;
            let guard = LiveGuard::new(&live);
            let (handler, limits, token) =
                (Arc::clone(&handler), Arc::clone(&limits), cancel.clone());
            let name = format!("zc-net-conn-{serial}");
            let spawned = registry::Registry::global().try_spawn(&name, move || {
                let _live = guard;
                handle_connection(stream, peer, handler.as_ref(), &limits, &token);
            });
            if let Ok(handle) = spawned {
                handles.push(handle);
            }
        };
        for handle in handles {
            // A connection thread that panicked has already been reported by the registry.
            let _ = handle.join();
        }
        outcome
    }
}

fn reject_busy(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
    let _ = stream.write_all(
        b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
    );
}

// ---------------------------------------------------------------------------------------------
// Reading requests
// ---------------------------------------------------------------------------------------------

/// The read half of a connection: the socket plus the bytes read ahead of the parser.
struct Reader {
    stream: TcpStream,
    buf: Vec<u8>,
    start: usize,
    timeout: Option<Duration>,
}

impl Reader {
    fn new(stream: TcpStream) -> Reader {
        Reader {
            stream,
            buf: Vec::with_capacity(8192),
            start: 0,
            timeout: None,
        }
    }

    fn buffered(&self) -> &[u8] {
        &self.buf[self.start..]
    }

    fn consume(&mut self, count: usize) {
        self.start += count;
        if self.start == self.buf.len() {
            self.buf.clear();
            self.start = 0;
        }
    }

    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        let timeout = timeout.max(Duration::from_millis(1));
        if self.timeout != Some(timeout) {
            self.stream.set_read_timeout(Some(timeout))?;
            self.timeout = Some(timeout);
        }
        Ok(())
    }

    /// Reads from the socket into the buffer; `Ok(0)` at end of stream.
    fn fill(&mut self) -> io::Result<usize> {
        if self.start > 0 && self.start * 2 > self.buf.len() {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        let mut chunk = [0u8; 8192];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(count) => {
                    self.buf.extend_from_slice(&chunk[..count]);
                    return Ok(count);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }

    /// Copies buffered bytes, or reads from the socket when nothing is buffered.
    fn read_some(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if !self.buffered().is_empty() {
            let count = self.buffered().len().min(out.len());
            out[..count].copy_from_slice(&self.buffered()[..count]);
            self.consume(count);
            return Ok(count);
        }
        loop {
            match self.stream.read(out) {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                other => return other,
            }
        }
    }

    /// One line without its terminator (`\r\n` or `\n`), at most `max` bytes.
    fn read_line(&mut self, max: usize) -> NetResult<Vec<u8>> {
        let mut scanned = 0;
        loop {
            if let Some(offset) = self.buffered()[scanned..].iter().position(|&b| b == b'\n') {
                let end = scanned + offset;
                let mut line = self.buffered()[..end].to_vec();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                self.consume(end + 1);
                return Ok(line);
            }
            scanned = self.buffered().len();
            if scanned > max {
                return Err(NetError::Protocol(
                    "a line of the request body is too long".into(),
                ));
            }
            match self.fill() {
                Ok(0) => {
                    return Err(NetError::Protocol("the request body ended early".into()));
                }
                Ok(_) => {}
                Err(err) => return Err(NetError::Io(err)),
            }
        }
    }
}

/// Why a request head could not be read or parsed; answered with `status`.
#[derive(Debug)]
struct Reject {
    status: u16,
    message: &'static str,
}

fn reject(status: u16, message: &'static str) -> Reject {
    Reject { status, message }
}

fn find_blank_line(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| at + from)
}

/// Reads one request head. `Ok(None)` when the peer closed or idled out before sending a byte.
fn read_head(reader: &mut Reader, limits: &ServerLimits) -> Result<Option<Vec<u8>>, Reject> {
    let mut first_byte_at: Option<Instant> = None;
    let mut searched: usize = 0;
    loop {
        // RFC 9112 section 2.2: ignore empty lines before the request line.
        while reader.buffered().starts_with(b"\r\n") {
            reader.consume(2);
        }
        if let Some(at) = find_blank_line(reader.buffered(), searched.saturating_sub(3)) {
            if at > limits.max_header_bytes {
                return Err(reject(431, "request header fields too large"));
            }
            let head = reader.buffered()[..at].to_vec();
            reader.consume(at + 4);
            return Ok(Some(head));
        }
        searched = reader.buffered().len();
        if searched > limits.max_header_bytes {
            return Err(reject(431, "request header fields too large"));
        }
        let timeout = match first_byte_at {
            Some(began) => match limits.header_timeout.checked_sub(began.elapsed()) {
                Some(left) if !left.is_zero() => left,
                _ => return Err(reject(408, "request head timed out")),
            },
            None if reader.buffered().is_empty() => limits.idle_timeout,
            None => limits.header_timeout,
        };
        if reader.set_timeout(timeout).is_err() {
            return Ok(None);
        }
        match reader.fill() {
            Ok(0) if reader.buffered().is_empty() => return Ok(None),
            Ok(0) => return Err(reject(400, "the request head ended early")),
            Ok(_) => {
                first_byte_at.get_or_insert_with(Instant::now);
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if reader.buffered().is_empty() {
                    return Ok(None);
                }
                return Err(reject(408, "request head timed out"));
            }
            Err(_) => return Ok(None),
        }
        if first_byte_at.is_none() {
            first_byte_at = Some(Instant::now());
        }
    }
}

/// The parsed request line and header fields.
struct RequestHead {
    method: String,
    target: String,
    minor: u8,
    headers: Headers,
}

/// The target without the content of its query: an authorization code arrives there.
impl std::fmt::Debug for RequestHead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let target = crate::url::address_for_message(&self.target);
        f.debug_struct("RequestHead")
            .field("method", &self.method)
            .field("target", &target)
            .field("minor", &self.minor)
            .field("headers", &self.headers)
            .finish()
    }
}

fn parse_head(head: &[u8], limits: &ServerLimits) -> Result<RequestHead, Reject> {
    let text = String::from_utf8_lossy(head);
    if text.contains('\0') {
        return Err(reject(400, "NUL byte in the request head"));
    }
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    if request_line.contains(['\r', '\n']) {
        return Err(reject(400, "bare line break in the request line"));
    }
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(reject(400, "malformed request line"));
    };
    if !is_valid_name(method) || target.is_empty() || target.chars().any(char::is_control) {
        return Err(reject(400, "malformed request line"));
    }
    let minor = match version {
        "HTTP/1.1" => 1,
        "HTTP/1.0" => 0,
        v if v.starts_with("HTTP/") => return Err(reject(505, "HTTP version not supported")),
        _ => return Err(reject(400, "malformed request line")),
    };
    let origin_form = target.starts_with('/') || target == "*";
    if !origin_form && !target.contains("://") && !method.eq_ignore_ascii_case("CONNECT") {
        return Err(reject(400, "malformed request target"));
    }
    let mut headers = Headers::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if line.contains(['\r', '\n']) {
            return Err(reject(400, "bare line break in a header field"));
        }
        if line.starts_with([' ', '\t']) {
            return Err(reject(400, "obsolete line folding is not accepted"));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(reject(400, "malformed header field"));
        };
        let value = value.trim_matches([' ', '\t']);
        if !is_valid_name(name) || !is_valid_value(value) {
            return Err(reject(400, "malformed header field"));
        }
        if headers.len() >= limits.max_header_count {
            return Err(reject(431, "too many header fields"));
        }
        headers.append(name, value);
    }
    Ok(RequestHead {
        method: method.to_string(),
        target: target.to_string(),
        minor,
        headers,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Framing {
    None,
    Length(u64),
    Chunked,
}

fn framing(head: &RequestHead, limits: &ServerLimits) -> Result<Framing, Reject> {
    let codings = head.headers.tokens("transfer-encoding");
    if !codings.is_empty() {
        if head.minor == 0 || head.headers.contains("content-length") {
            return Err(reject(400, "conflicting message framing"));
        }
        if codings != ["chunked"] {
            return Err(reject(501, "unsupported transfer coding"));
        }
        return Ok(Framing::Chunked);
    }
    match head.headers.content_length() {
        Err(_) => Err(reject(400, "invalid Content-Length")),
        Ok(None) | Ok(Some(0)) => Ok(Framing::None),
        Ok(Some(length)) if length > limits.max_body_bytes as u64 => {
            Err(reject(413, "request body too large"))
        }
        Ok(Some(length)) => Ok(Framing::Length(length)),
    }
}

// ---------------------------------------------------------------------------------------------
// IncomingRequest
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChunkState {
    Size,
    Data(u64),
    DataEnd,
    Done,
}

#[derive(Debug)]
enum BodyState {
    Empty,
    Length(u64),
    Chunked(ChunkState),
}

/// A request as the handler sees it: the head, and the body to be read.
pub struct IncomingRequest<'a> {
    /// The method as sent (`GET`, `POST`, ...).
    pub method: String,
    /// The request target as sent: path and query, `*`, or an absolute URI.
    pub target: String,
    /// The header fields.
    pub headers: Headers,
    /// The client's address.
    pub peer: SocketAddr,
    minor: u8,
    path: String,
    query: Option<String>,
    reader: &'a mut Reader,
    body: BodyState,
    delivered: u64,
    body_timeout: Duration,
    max_body: usize,
    cancel: CancelToken,
    detached: bool,
}

/// The path and query of a request target (absolute-form targets lose scheme and authority).
fn split_target(target: &str) -> (String, Option<String>) {
    let origin = match target.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]),
        None => target,
    };
    let origin = origin.split('#').next().unwrap_or("");
    match origin.split_once('?') {
        Some((path, query)) => (path.to_string(), Some(query.to_string())),
        None => (origin.to_string(), None),
    }
}

impl<'a> IncomingRequest<'a> {
    /// The path without the query (percent-escapes are left as sent).
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The query string without the `?`, when the target has one.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// The query decoded into name and value pairs.
    pub fn query_pairs(&self) -> Vec<(String, String)> {
        self.query.as_deref().map(search_params).unwrap_or_default()
    }

    /// The first value of a header field.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)
    }

    /// True for HTTP/1.1 requests (false for HTTP/1.0).
    pub fn is_http11(&self) -> bool {
        self.minor == 1
    }

    /// The token that is cancelled when the server is: long-running handlers must watch it.
    pub fn cancel(&self) -> &CancelToken {
        &self.cancel
    }

    /// True once the whole body has been read.
    pub fn body_finished(&self) -> bool {
        match &self.body {
            BodyState::Empty => true,
            BodyState::Length(left) => *left == 0,
            BodyState::Chunked(state) => *state == ChunkState::Done,
        }
    }

    fn io_error(&self, err: io::Error) -> NetError {
        if matches!(
            err.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ) {
            return NetError::Timeout(Phase::Body);
        }
        NetError::from_io_checked(err, &self.cancel)
    }

    /// Reads up to `buf.len()` bytes of the body; `Ok(0)` at its end.
    pub fn read_body(&mut self, buf: &mut [u8]) -> NetResult<usize> {
        self.cancel.check()?;
        self.reader
            .set_timeout(self.body_timeout)
            .map_err(NetError::Io)?;
        match self.body {
            BodyState::Empty => Ok(0),
            BodyState::Length(left) => {
                if left == 0 || buf.is_empty() {
                    return Ok(0);
                }
                let want = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
                let count = self
                    .reader
                    .read_some(&mut buf[..want])
                    .map_err(|err| self.io_error(err))?;
                if count == 0 {
                    self.cancel.check()?;
                    return Err(NetError::Protocol("the request body ended early".into()));
                }
                self.body = BodyState::Length(left - count as u64);
                self.delivered += count as u64;
                Ok(count)
            }
            BodyState::Chunked(_) => self.read_chunked(buf),
        }
    }

    fn read_chunked(&mut self, buf: &mut [u8]) -> NetResult<usize> {
        loop {
            let BodyState::Chunked(state) = self.body else {
                return Ok(0);
            };
            match state {
                ChunkState::Done => return Ok(0),
                ChunkState::Size => {
                    let line = self
                        .reader
                        .read_line(MAX_LINE)
                        .map_err(|err| self.cancelled_or(err))?;
                    let text = String::from_utf8_lossy(&line);
                    let digits = text.split(';').next().unwrap_or("").trim();
                    let size = match u64::from_str_radix(digits, 16) {
                        Ok(size) if !digits.is_empty() && !digits.starts_with(['+', '-']) => size,
                        _ => return Err(NetError::Protocol("invalid chunk size".into())),
                    };
                    if size == 0 {
                        self.read_trailers()?;
                        self.body = BodyState::Chunked(ChunkState::Done);
                    } else {
                        self.body = BodyState::Chunked(ChunkState::Data(size));
                    }
                }
                ChunkState::Data(left) => {
                    if buf.is_empty() {
                        return Ok(0);
                    }
                    let want = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
                    let count = self
                        .reader
                        .read_some(&mut buf[..want])
                        .map_err(|err| self.io_error(err))?;
                    if count == 0 {
                        self.cancel.check()?;
                        return Err(NetError::Protocol("the request body ended early".into()));
                    }
                    self.delivered += count as u64;
                    let left = left - count as u64;
                    self.body = BodyState::Chunked(if left == 0 {
                        ChunkState::DataEnd
                    } else {
                        ChunkState::Data(left)
                    });
                    return Ok(count);
                }
                ChunkState::DataEnd => {
                    let line = self
                        .reader
                        .read_line(MAX_LINE)
                        .map_err(|err| self.cancelled_or(err))?;
                    if !line.is_empty() {
                        return Err(NetError::Protocol(
                            "missing line break after a chunk".into(),
                        ));
                    }
                    self.body = BodyState::Chunked(ChunkState::Size);
                }
            }
        }
    }

    fn read_trailers(&mut self) -> NetResult<()> {
        let mut total = 0;
        loop {
            let line = self
                .reader
                .read_line(MAX_LINE)
                .map_err(|err| self.cancelled_or(err))?;
            if line.is_empty() {
                return Ok(());
            }
            total += line.len();
            if total > MAX_TRAILER_BYTES {
                return Err(NetError::Protocol(
                    "the request trailers are too long".into(),
                ));
            }
        }
    }

    fn cancelled_or(&self, err: NetError) -> NetError {
        match self.cancel.reason() {
            Some(reason) => NetError::Cancelled(reason),
            None => match err {
                NetError::Io(io) => self.io_error(io),
                other => other,
            },
        }
    }

    /// Reads the whole body, failing with [`NetError::TooLarge`] when it exceeds `limit` bytes.
    pub fn read_body_limited(&mut self, limit: usize) -> NetResult<Vec<u8>> {
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let count = self.read_body(&mut chunk)?;
            if count == 0 {
                return Ok(body);
            }
            if body.len() + count > limit {
                return Err(NetError::TooLarge { limit });
            }
            body.extend_from_slice(&chunk[..count]);
        }
    }

    /// Reads the whole body within the server's [`ServerLimits::max_body_bytes`].
    pub fn read_body_all(&mut self) -> NetResult<Vec<u8>> {
        self.read_body_limited(self.max_body)
    }

    /// The whole body as text (invalid UTF-8 becomes U+FFFD).
    pub fn read_body_text(&mut self) -> NetResult<String> {
        Ok(String::from_utf8_lossy(&self.read_body_all()?).into_owned())
    }

    /// The whole body parsed as JSON.
    pub fn read_body_json(&mut self) -> NetResult<serde_json::Value> {
        let bytes = self.read_body_all()?;
        serde_json::from_slice(&bytes)
            .map_err(|err| NetError::Protocol(format!("the request body is not valid JSON: {err}")))
    }

    /// Reads and discards what is left of the body, up to a small bound. True when the body is
    /// finished, so that the connection can serve another request.
    fn drain(&mut self) -> bool {
        if self.body_finished() {
            return true;
        }
        let mut thrown = 0u64;
        let mut chunk = [0u8; 4096];
        while thrown < DRAIN_LIMIT {
            match self.read_body(&mut chunk) {
                Ok(0) => return true,
                Ok(count) => thrown += count as u64,
                Err(_) => return false,
            }
        }
        self.body_finished()
    }

    /// For the WebSocket upgrade: gives up the request body and returns the bytes the parser
    /// had already read beyond the head (the first frames, if the client sent any early).
    pub(crate) fn take_upgrade_leftover(&mut self) -> Vec<u8> {
        self.detached = true;
        let leftover = self.reader.buffered().to_vec();
        let count = leftover.len();
        self.reader.consume(count);
        leftover
    }
}

// ---------------------------------------------------------------------------------------------
// ResponseWriter
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Pending,
    Streaming { chunked: bool },
    Finished,
}

/// The status text of a code (`OK`, `Not Found`, ...), empty for unknown codes.
pub fn reason_phrase(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        426 => "Upgrade Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

/// `Date` header text for a Unix time in seconds (`Thu, 01 Jan 1970 00:00:00 GMT`).
pub fn http_date(unix_secs: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = unix_secs.div_euclid(86_400);
    let in_day = unix_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let day_name = DAYS[weekday(unix_secs.saturating_mul(1000)) as usize % 7];
    let month_name = MONTHS[(month as usize).clamp(1, 12) - 1];
    format!(
        "{day_name}, {day:02} {month_name} {year:04} {:02}:{:02}:{:02} GMT",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}

fn now_secs() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(0),
        Err(_) => 0,
    }
}

/// The answer to one request. Set the status and headers, then either [`ResponseWriter::send`]
/// the whole body, or stream it with [`ResponseWriter::start_stream`] /
/// [`ResponseWriter::start_sse`].
pub struct ResponseWriter<'a> {
    stream: &'a mut TcpStream,
    status: u16,
    reason: Option<String>,
    headers: Headers,
    state: State,
    head_request: bool,
    http11: bool,
    persistent: bool,
    detached: bool,
    broken: bool,
}

impl<'a> ResponseWriter<'a> {
    fn new(stream: &'a mut TcpStream, head_request: bool, http11: bool, persistent: bool) -> Self {
        ResponseWriter {
            stream,
            status: 200,
            reason: None,
            headers: Headers::new(),
            state: State::Pending,
            head_request,
            http11,
            persistent,
            detached: false,
            broken: false,
        }
    }

    /// Sets the status code (default 200). Only possible before the head is sent.
    pub fn status(&mut self, status: u16) -> &mut Self {
        self.status = status;
        self
    }

    /// Sets a custom reason phrase.
    pub fn reason(&mut self, reason: &str) -> &mut Self {
        self.reason = Some(reason.to_string());
        self
    }

    /// Replaces the header field of that name.
    pub fn header(&mut self, name: &str, value: &str) -> &mut Self {
        self.headers.set(name, value);
        self
    }

    /// The header fields that will be sent (the framing fields are added when the head goes out).
    pub fn headers_mut(&mut self) -> &mut Headers {
        &mut self.headers
    }

    /// True once the head has been sent.
    pub fn started(&self) -> bool {
        self.state != State::Pending
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> NetResult<()> {
        let result = self
            .stream
            .write_all(bytes)
            .and_then(|()| self.stream.flush());
        result.map_err(|err| {
            self.broken = true;
            if matches!(
                err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) {
                NetError::Timeout(Phase::Body)
            } else {
                NetError::Io(err)
            }
        })
    }

    fn bodyless_status(&self) -> bool {
        self.status < 200 || self.status == 204 || self.status == 304
    }

    /// The head: status line, the handler's fields, then `Date`, framing and `Connection`.
    fn build_head(&mut self, length: Option<u64>, chunked: bool) -> NetResult<Vec<u8>> {
        if !(100..=999).contains(&self.status) {
            return Err(NetError::Protocol(format!(
                "invalid response status {}",
                self.status
            )));
        }
        self.headers.validate()?;
        let reason = self
            .reason
            .clone()
            .unwrap_or_else(|| reason_phrase(self.status).to_string());
        if reason.chars().any(char::is_control) {
            return Err(NetError::Protocol("invalid response reason phrase".into()));
        }
        let closing = !self.persistent || (!chunked && length.is_none() && !self.bodyless_status());
        let mut head = format!("HTTP/1.1 {} {}\r\n", self.status, reason).into_bytes();
        for (name, value) in self.headers.iter() {
            head.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        if !self.headers.contains("date") {
            head.extend_from_slice(format!("Date: {}\r\n", http_date(now_secs())).as_bytes());
        }
        if self.bodyless_status() {
            // 1xx, 204 and 304 carry no framing fields.
        } else if chunked {
            if !self.headers.contains("transfer-encoding") {
                head.extend_from_slice(b"Transfer-Encoding: chunked\r\n");
            }
        } else if let Some(length) = length
            && !self.headers.contains("content-length")
        {
            head.extend_from_slice(format!("Content-Length: {length}\r\n").as_bytes());
        }
        if closing && !self.headers.has_token("connection", "close") {
            head.extend_from_slice(b"Connection: close\r\n");
        }
        head.extend_from_slice(b"\r\n");
        if closing {
            self.persistent = false;
        }
        Ok(head)
    }

    fn require_pending(&self) -> NetResult<()> {
        if self.state == State::Pending {
            return Ok(());
        }
        Err(NetError::Protocol(
            "the response head was already sent".into(),
        ))
    }

    /// Sends the whole response: head and `body`, with `Content-Length`.
    pub fn send(&mut self, body: impl AsRef<[u8]>) -> NetResult<()> {
        self.require_pending()?;
        let body = body.as_ref();
        let mut out = self.build_head(Some(body.len() as u64), false)?;
        if !self.head_request && !self.bodyless_status() {
            out.extend_from_slice(body);
        }
        self.state = State::Finished;
        self.write_bytes(&out)
    }

    /// Sends `text` as the body with `Content-Type: text/plain; charset=utf-8` unless a content
    /// type was set.
    pub fn send_text(&mut self, text: &str) -> NetResult<()> {
        self.headers
            .set_if_absent("Content-Type", "text/plain; charset=utf-8");
        self.send(text.as_bytes())
    }

    /// Sends `value` as JSON with `Content-Type: application/json`.
    pub fn send_json(&mut self, value: &serde_json::Value) -> NetResult<()> {
        self.headers
            .set_if_absent("Content-Type", "application/json");
        let body = serde_json::to_vec(value)
            .map_err(|err| NetError::Protocol(format!("cannot serialize the response: {err}")))?;
        self.send(body)
    }

    /// Sends the head of a streamed response: `Transfer-Encoding: chunked` for HTTP/1.1
    /// clients, a body delimited by closing the connection for HTTP/1.0 ones. Follow with
    /// [`ResponseWriter::write_chunk`] and [`ResponseWriter::finish`] (the server finishes a
    /// stream the handler leaves open).
    pub fn start_stream(&mut self) -> NetResult<()> {
        self.require_pending()?;
        let chunked = self.http11 && !self.bodyless_status();
        if !chunked {
            self.persistent = false;
        }
        let head = self.build_head(None, chunked)?;
        self.state = State::Streaming { chunked };
        self.write_bytes(&head)
    }

    /// Writes one chunk of a streamed response and flushes it to the socket.
    pub fn write_chunk(&mut self, data: &[u8]) -> NetResult<()> {
        let State::Streaming { chunked } = self.state else {
            return Err(NetError::Protocol("the response is not streaming".into()));
        };
        if data.is_empty() || self.head_request {
            return Ok(());
        }
        if !chunked {
            return self.write_bytes(data);
        }
        let mut frame = format!("{:x}\r\n", data.len()).into_bytes();
        frame.extend_from_slice(data);
        frame.extend_from_slice(b"\r\n");
        self.write_bytes(&frame)
    }

    /// Ends a streamed response.
    pub fn finish(&mut self) -> NetResult<()> {
        match self.state {
            State::Streaming { chunked } => {
                self.state = State::Finished;
                if chunked && !self.head_request {
                    return self.write_bytes(b"0\r\n\r\n");
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Starts a server-sent events response (`text/event-stream`, no caching, no proxy
    /// buffering). Follow with [`ResponseWriter::send_event`] and friends.
    pub fn start_sse(&mut self) -> NetResult<()> {
        self.headers
            .set_if_absent("Content-Type", "text/event-stream; charset=utf-8");
        self.headers.set_if_absent("Cache-Control", "no-cache");
        self.headers.set_if_absent("X-Accel-Buffering", "no");
        self.start_stream()
    }

    /// Sends one server-sent event: optional `event` name and `id`, `data` split into one
    /// `data:` line per line of text.
    pub fn send_event(
        &mut self,
        event: Option<&str>,
        data: &str,
        id: Option<&str>,
    ) -> NetResult<()> {
        let mut text = String::with_capacity(data.len() + 32);
        if let Some(event) = event {
            if event.contains(['\r', '\n']) {
                return Err(NetError::Protocol(
                    "an SSE event name cannot contain a line break".into(),
                ));
            }
            text.push_str(&format!("event: {event}\n"));
        }
        if let Some(id) = id {
            if id.contains(['\r', '\n', '\0']) {
                return Err(NetError::Protocol(
                    "an SSE id cannot contain a line break".into(),
                ));
            }
            text.push_str(&format!("id: {id}\n"));
        }
        let normalized = data.replace("\r\n", "\n").replace('\r', "\n");
        for line in normalized.split('\n') {
            text.push_str("data: ");
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
        self.write_chunk(text.as_bytes())
    }

    /// Sends a comment line (`: text`), the usual keep-alive of an idle event stream.
    pub fn send_comment(&mut self, comment: &str) -> NetResult<()> {
        let mut text = String::new();
        for line in comment
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .split('\n')
        {
            text.push_str(": ");
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
        self.write_chunk(text.as_bytes())
    }

    /// Sends a `retry:` field: the reconnection delay the client should use.
    pub fn send_retry(&mut self, millis: u64) -> NetResult<()> {
        self.write_chunk(format!("retry: {millis}\n\n").as_bytes())
    }

    /// Sends a plain-text error response if nothing was sent yet.
    fn send_error(&mut self, status: u16, message: &str) {
        if self.state != State::Pending {
            return;
        }
        self.headers = Headers::new();
        self.reason = None;
        self.status = status;
        self.persistent = false;
        let _ = self.send_text(message);
    }

    /// For the WebSocket upgrade: a second handle on the socket, and the end of this response
    /// (the writer must not touch the connection afterwards).
    pub(crate) fn take_upgrade_stream(&mut self) -> NetResult<TcpStream> {
        self.require_pending()?;
        let stream = self.stream.try_clone()?;
        self.state = State::Finished;
        self.detached = true;
        Ok(stream)
    }

    /// Writes bytes straight to the socket (the `101` head of an upgrade).
    pub(crate) fn write_raw(&mut self, bytes: &[u8]) -> NetResult<()> {
        self.write_bytes(bytes)
    }

    /// True when this response may be followed by another request on the connection.
    fn keeps_alive(&self) -> bool {
        self.persistent && !self.detached && !self.broken && self.state == State::Finished
    }
}

// ---------------------------------------------------------------------------------------------
// One connection
// ---------------------------------------------------------------------------------------------

fn error_status(err: &NetError) -> u16 {
    match err {
        NetError::TooLarge { .. } => 413,
        NetError::Protocol(_) | NetError::InvalidUrl(_) => 400,
        NetError::Timeout(_) => 408,
        NetError::Unsupported(_) => 501,
        _ => 500,
    }
}

fn error_text(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        408 => "Request Timeout",
        413 => "Content Too Large",
        501 => "Not Implemented",
        _ => "Internal Server Error",
    }
}

fn reply_reject(stream: &mut TcpStream, rejected: &Reject) {
    let mut writer = ResponseWriter::new(stream, false, true, false);
    writer.send_error(rejected.status, rejected.message);
}

fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    handler: &dyn Handler,
    limits: &ServerLimits,
    cancel: &CancelToken,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(limits.write_timeout));
    let (Ok(mut write_half), Ok(killer)) = (stream.try_clone(), stream.try_clone()) else {
        return;
    };
    // The callback owns a duplicate of the socket, so it can never act on a reused descriptor.
    let _on_cancel = cancel.on_cancel(move |_| {
        let _ = killer.shutdown(Shutdown::Both);
    });
    let mut reader = Reader::new(stream);
    loop {
        if cancel.is_cancelled() {
            return;
        }
        let head = match read_head(&mut reader, limits) {
            Ok(Some(head)) => head,
            Ok(None) => break,
            Err(rejected) => {
                reply_reject(&mut write_half, &rejected);
                break;
            }
        };
        let parsed = match parse_head(&head, limits).and_then(|parsed| {
            let kind = framing(&parsed, limits)?;
            Ok((parsed, kind))
        }) {
            Ok(pair) => pair,
            Err(rejected) => {
                reply_reject(&mut write_half, &rejected);
                break;
            }
        };
        let (head, kind) = parsed;
        let persistent = head.minor == 1 && !head.headers.has_token("connection", "close");
        if head.minor == 1
            && kind != Framing::None
            && head
                .headers
                .get("expect")
                .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"))
            && write_half
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                .is_err()
        {
            break;
        }
        let (path, query) = split_target(&head.target);
        let head_request = head.method.eq_ignore_ascii_case("HEAD");
        let mut request = IncomingRequest {
            method: head.method,
            target: head.target,
            headers: head.headers,
            peer,
            minor: head.minor,
            path,
            query,
            reader: &mut reader,
            body: match kind {
                Framing::None => BodyState::Empty,
                Framing::Length(length) => BodyState::Length(length),
                Framing::Chunked => BodyState::Chunked(ChunkState::Size),
            },
            delivered: 0,
            body_timeout: limits.body_timeout,
            cancel: cancel.clone(),
            detached: false,
            max_body: limits.max_body_bytes,
        };
        let mut response =
            ResponseWriter::new(&mut write_half, head_request, head.minor == 1, persistent);
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
            handler.handle(&mut request, &mut response)
        }));
        if request.detached || response.detached {
            return;
        }
        match outcome {
            Ok(Ok(())) => match response.state {
                State::Pending => response.send_error(500, "the handler produced no response"),
                _ => {
                    let _ = response.finish();
                }
            },
            Ok(Err(err)) => {
                if err.is_cancelled() {
                    return;
                }
                let status = error_status(&err);
                response.send_error(status, error_text(status));
                response.persistent = false;
            }
            Err(_) => {
                response.send_error(500, error_text(500));
                response.persistent = false;
            }
        }
        if !(response.keeps_alive() && request.drain()) {
            break;
        }
    }
    let _ = write_half.shutdown(Shutdown::Both);
}

/// A loopback origin for the tests of the client-side modules: a [`Server`] on its own thread,
/// stopped (and joined) when dropped.
#[cfg(test)]
pub(crate) mod testing {
    use std::net::SocketAddr;
    use std::thread;

    use zc_rt::{CancelReason, CancelToken};

    use super::{IncomingRequest, ResponseWriter, Server};
    use crate::error::NetResult;

    pub(crate) struct Origin {
        pub(crate) addr: SocketAddr,
        cancel: CancelToken,
        thread: Option<thread::JoinHandle<NetResult<()>>>,
    }

    impl Origin {
        pub(crate) fn start<F>(handler: F) -> Origin
        where
            F: Fn(&mut IncomingRequest<'_>, &mut ResponseWriter<'_>) -> NetResult<()>
                + Send
                + Sync
                + 'static,
        {
            let server = Server::bind("127.0.0.1:0").expect("bind");
            let addr = server.local_addr();
            let cancel = CancelToken::new();
            let token = cancel.clone();
            let thread = thread::spawn(move || server.serve(handler, &token));
            Origin {
                addr,
                cancel,
                thread: Some(thread),
            }
        }

        pub(crate) fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.addr)
        }
    }

    impl Drop for Origin {
        fn drop(&mut self) {
            self.cancel.cancel(CancelReason::Shutdown);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use zc_rt::CancelReason;

    /// The debug text of a request's head holds neither the content of the target's query (an
    /// authorization code arrives there) nor a header's value. The failure says what leaked.
    #[test]
    fn the_debug_text_of_a_request_head_holds_no_query_and_no_value() {
        let head = b"GET /callback?code=hidden-code HTTP/1.1\r\nHost: t\r\nX-Key: hidden-value";
        let Ok(parsed) = parse_head(head, &ServerLimits::default()) else {
            panic!("the head parses");
        };
        let text = format!("{parsed:?}");
        assert!(!text.contains("hidden-code"), "the text holds the query");
        assert!(!text.contains("hidden-value"), "the text holds a value");
        assert!(text.contains("/callback"), "the text lacks the path");
    }

    /// A server on a loopback port, served from its own thread; stopped when dropped.
    struct Running {
        addr: SocketAddr,
        cancel: CancelToken,
        thread: Option<thread::JoinHandle<NetResult<()>>>,
    }

    impl Running {
        fn start<F>(handler: F) -> Running
        where
            F: Fn(&mut IncomingRequest<'_>, &mut ResponseWriter<'_>) -> NetResult<()>
                + Send
                + Sync
                + 'static,
        {
            Running::with_limits(handler, ServerLimits::default())
        }

        fn with_limits<F>(handler: F, limits: ServerLimits) -> Running
        where
            F: Fn(&mut IncomingRequest<'_>, &mut ResponseWriter<'_>) -> NetResult<()>
                + Send
                + Sync
                + 'static,
        {
            let server = Server::bind("127.0.0.1:0")
                .expect("bind")
                .with_limits(limits);
            let addr = server.local_addr();
            let cancel = CancelToken::new();
            let token = cancel.clone();
            let thread = thread::spawn(move || server.serve(handler, &token));
            Running {
                addr,
                cancel,
                thread: Some(thread),
            }
        }

        fn client(&self) -> RawClient {
            RawClient::connect(self.addr)
        }

        fn stop(&mut self) -> (Duration, NetResult<()>) {
            let started = Instant::now();
            self.cancel.cancel(CancelReason::User);
            let joined = self.thread.take().expect("still running").join();
            (
                started.elapsed(),
                joined.expect("the serve thread must not panic"),
            )
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            if self.thread.is_some() {
                let _ = self.stop();
            }
        }
    }

    struct Reply {
        status: u16,
        headers: Headers,
        body: Vec<u8>,
    }

    impl Reply {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.body).into_owned()
        }
    }

    /// A client that speaks raw bytes, so that the tests see exactly what is on the wire.
    struct RawClient {
        stream: TcpStream,
        buf: Vec<u8>,
    }

    impl RawClient {
        fn connect(addr: SocketAddr) -> RawClient {
            let stream = TcpStream::connect(addr).expect("connect");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            RawClient {
                stream,
                buf: Vec::new(),
            }
        }

        fn send(&mut self, bytes: &[u8]) {
            self.stream.write_all(bytes).expect("send");
        }

        fn fill(&mut self) -> usize {
            let mut chunk = [0u8; 4096];
            let count = self.stream.read(&mut chunk).unwrap_or(0);
            self.buf.extend_from_slice(&chunk[..count]);
            count
        }

        fn read_until(&mut self, marker: &[u8]) -> Vec<u8> {
            loop {
                if let Some(at) = self.buf.windows(marker.len()).position(|w| w == marker) {
                    return self.buf.drain(..at + marker.len()).collect();
                }
                assert!(
                    self.fill() > 0,
                    "the connection ended before {:?}",
                    String::from_utf8_lossy(marker)
                );
            }
        }

        fn read_exact_n(&mut self, count: usize) -> Vec<u8> {
            while self.buf.len() < count {
                assert!(self.fill() > 0, "the connection ended early");
            }
            self.buf.drain(..count).collect()
        }

        fn read_to_close(&mut self) -> Vec<u8> {
            while self.fill() > 0 {}
            std::mem::take(&mut self.buf)
        }

        fn read_head(&mut self) -> (u16, Headers) {
            let head = String::from_utf8(self.read_until(b"\r\n\r\n")).expect("utf-8 head");
            let mut lines = head.trim_end().split("\r\n");
            let status_line = lines.next().expect("status line");
            let status = status_line
                .split(' ')
                .nth(1)
                .expect("status")
                .parse()
                .expect("number");
            let mut headers = Headers::new();
            for line in lines {
                let (name, value) = line.split_once(':').expect("header line");
                headers.append(name, value.trim());
            }
            (status, headers)
        }

        fn read_reply(&mut self) -> Reply {
            let (status, headers) = self.read_head();
            let body = if headers.has_token("transfer-encoding", "chunked") {
                let mut body = Vec::new();
                loop {
                    let line = String::from_utf8(self.read_until(b"\r\n")).expect("size line");
                    let size = usize::from_str_radix(line.trim(), 16).expect("hex size");
                    if size == 0 {
                        self.read_until(b"\r\n");
                        break;
                    }
                    body.extend(self.read_exact_n(size));
                    self.read_exact_n(2);
                }
                body
            } else if let Some(length) = headers.get("content-length") {
                self.read_exact_n(length.parse().expect("length"))
            } else {
                self.read_to_close()
            };
            Reply {
                status,
                headers,
                body,
            }
        }

        fn is_closed(&mut self) -> bool {
            self.buf.is_empty() && self.fill() == 0
        }
    }

    fn get(path: &str) -> Vec<u8> {
        format!("GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n").into_bytes()
    }

    fn hello(
        request: &mut IncomingRequest<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> NetResult<()> {
        let text = format!(
            "{} {} {:?}",
            request.method,
            request.path(),
            request.query_pairs()
        );
        response.send_text(&text)
    }

    #[test]
    fn http_date_matches_the_rfc_examples() {
        assert_eq!(http_date(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(http_date(784_111_777), "Sun, 06 Nov 1994 08:49:37 GMT");
        assert_eq!(http_date(1_700_000_000), "Tue, 14 Nov 2023 22:13:20 GMT");
        assert_eq!(http_date(951_782_400), "Tue, 29 Feb 2000 00:00:00 GMT");
        assert_eq!(http_date(-1), "Wed, 31 Dec 1969 23:59:59 GMT");
    }

    #[test]
    fn answers_a_get_with_framing_headers_and_the_parsed_target() {
        let server = Running::start(hello);
        let mut client = server.client();
        client.send(&get("/a/b%20c?x=1&y=two%20words"));
        let reply = client.read_reply();
        assert_eq!(reply.status, 200);
        assert_eq!(
            reply.text(),
            "GET /a/b%20c [(\"x\", \"1\"), (\"y\", \"two words\")]"
        );
        assert_eq!(
            reply.headers.get("content-length"),
            Some(reply.body.len().to_string().as_str())
        );
        assert_eq!(
            reply.headers.get("content-type"),
            Some("text/plain; charset=utf-8")
        );
        assert!(
            reply
                .headers
                .get("date")
                .is_some_and(|date| date.ends_with(" GMT"))
        );
        assert!(reply.headers.has_token("connection", "close"));
        assert!(client.is_closed());
    }

    #[test]
    fn keep_alive_serves_several_requests_on_one_connection() {
        let server = Running::start(hello);
        let mut client = server.client();
        for path in ["/one", "/two", "/three"] {
            client.send(format!("GET {path} HTTP/1.1\r\nHost: t\r\n\r\n").as_bytes());
            let reply = client.read_reply();
            assert_eq!(reply.status, 200);
            assert!(reply.text().contains(path));
            assert!(!reply.headers.has_token("connection", "close"));
        }
        client.send(
            b"GET /pipelined-a HTTP/1.1\r\nHost: t\r\n\r\n\
              GET /pipelined-b HTTP/1.1\r\nHost: t\r\n\r\n",
        );
        assert!(client.read_reply().text().contains("pipelined-a"));
        assert!(client.read_reply().text().contains("pipelined-b"));
    }

    #[test]
    fn echoes_content_length_and_chunked_request_bodies() {
        let server = Running::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let body = request.read_body_all()?;
                response.send(body)
            },
        );
        let mut client = server.client();
        client.send(b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 11\r\n\r\nhello world");
        assert_eq!(client.read_reply().text(), "hello world");
        client.send(
            b"POST /e HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n\
              6;ext=1\r\n world\r\n0\r\nTrailer-X: y\r\n\r\n",
        );
        assert_eq!(client.read_reply().text(), "hello world");
        client.send(b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(client.read_reply().body, b"");
    }

    #[test]
    fn a_chunked_body_split_across_packets_is_reassembled() {
        let server = Running::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let body = request.read_body_text()?;
                response.send_text(&body)
            },
        );
        let mut client = server.client();
        for piece in [
            &b"POST /e HTTP/1.1\r\nHost: t\r\nTransfer-Enc"[..],
            b"oding: chunked\r\n\r\n3\r",
            b"\nabc\r\n",
            b"2\r\nde",
            b"\r\n0\r\n",
            b"\r\n",
        ] {
            client.send(piece);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(client.read_reply().text(), "abcde");
    }

    #[test]
    fn expect_continue_is_answered_before_the_body_is_sent() {
        let server = Running::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let body = request.read_body_text()?;
                response.send_text(&body)
            },
        );
        let mut client = server.client();
        client.send(
            b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 4\r\nExpect: 100-continue\r\n\r\n",
        );
        let (status, _) = client.read_head();
        assert_eq!(status, 100);
        client.send(b"data");
        assert_eq!(client.read_reply().text(), "data");
    }

    #[test]
    fn body_limits_answer_413_without_running_the_handler() {
        let ran = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&ran);
        let limits = ServerLimits {
            max_body_bytes: 16,
            ..ServerLimits::default()
        };
        let server = Running::with_limits(
            move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                seen.store(true, Ordering::SeqCst);
                let body = request.read_body_all()?;
                response.send(format!("{} bytes", body.len()))
            },
            limits,
        );
        let mut client = server.client();
        client.send(b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 17\r\n\r\n");
        let reply = client.read_reply();
        assert_eq!(reply.status, 413);
        assert!(!ran.load(Ordering::SeqCst));
        assert!(client.is_closed());
        let mut client = server.client();
        client.send(b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 16\r\n\r\n0123456789abcdef");
        let reply = client.read_reply();
        assert_eq!((reply.status, reply.text().as_str()), (200, "16 bytes"));
    }

    #[test]
    fn a_chunked_body_over_the_limit_fails_the_read_and_answers_413() {
        let limits = ServerLimits {
            max_body_bytes: 8,
            ..ServerLimits::default()
        };
        let server = Running::with_limits(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let body = request.read_body_all()?;
                response.send(body)
            },
            limits,
        );
        let mut client = server.client();
        client.send(
            b"POST /e HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n\
              5\r\nhello\r\n5\r\nworld\r\n0\r\n\r\n",
        );
        assert_eq!(client.read_reply().status, 413);
        let mut client = server.client();
        client.send(
            b"POST /e HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n\
              4\r\nabcd\r\n4\r\nefgh\r\n0\r\n\r\n",
        );
        assert_eq!(client.read_reply().text(), "abcdefgh");
    }

    #[test]
    fn a_handler_may_set_a_smaller_limit_of_its_own() {
        let server = Running::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let body = request.read_body_limited(3)?;
                response.send(body)
            },
        );
        let mut client = server.client();
        client.send(b"POST /e HTTP/1.1\r\nHost: t\r\nContent-Length: 4\r\n\r\nabcd");
        assert_eq!(client.read_reply().status, 413);
    }

    #[test]
    fn streams_a_chunked_response_that_arrives_piece_by_piece() {
        let gate = Arc::new(AtomicBool::new(false));
        let opened = Arc::clone(&gate);
        let server = Running::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.header("X-Mode", "stream");
                response.start_stream()?;
                response.write_chunk(b"first")?;
                let cancel = CancelToken::new();
                for _ in 0..400 {
                    if opened.load(Ordering::SeqCst) {
                        break;
                    }
                    cancel.wait(Duration::from_millis(5));
                }
                response.write_chunk(b"second")?;
                response.write_chunk(b"")?;
                response.write_chunk(b"third")
            },
        );
        let mut client = server.client();
        client.send(b"GET /s HTTP/1.1\r\nHost: t\r\n\r\n");
        let (status, headers) = client.read_head();
        assert_eq!(status, 200);
        assert_eq!(headers.get("transfer-encoding"), Some("chunked"));
        assert_eq!(headers.get("x-mode"), Some("stream"));
        assert!(!headers.contains("content-length"));
        assert_eq!(client.read_until(b"first\r\n"), b"5\r\nfirst\r\n");
        gate.store(true, Ordering::SeqCst);
        let rest = client.read_until(b"0\r\n\r\n");
        assert_eq!(rest, b"6\r\nsecond\r\n5\r\nthird\r\n0\r\n\r\n");
    }

    #[test]
    fn http_1_0_clients_get_an_unframed_body_and_a_closed_connection() {
        let server = Running::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.start_stream()?;
                response.write_chunk(b"abc")?;
                response.write_chunk(b"def")
            },
        );
        let mut client = server.client();
        client.send(b"GET /s HTTP/1.0\r\n\r\n");
        let reply = client.read_reply();
        assert_eq!(reply.text(), "abcdef");
        assert!(!reply.headers.contains("transfer-encoding"));
        assert!(reply.headers.has_token("connection", "close"));
    }

    #[test]
    fn server_sent_events_reach_a_raw_client_one_event_at_a_time() {
        let acknowledged = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&acknowledged);
        let server = Running::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.start_sse()?;
                response.send_retry(1500)?;
                response.send_event(None, "one", Some("1"))?;
                let cancel = CancelToken::new();
                for _ in 0..400 {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    cancel.wait(Duration::from_millis(5));
                }
                response.send_comment("keep-alive")?;
                response.send_event(Some("update"), "line a\nline b\r\nline c", None)?;
                response.send_event(Some("done"), "", None)
            },
        );
        let mut client = server.client();
        client.send(b"GET /events HTTP/1.1\r\nHost: t\r\nAccept: text/event-stream\r\n\r\n");
        let (status, headers) = client.read_head();
        assert_eq!(status, 200);
        assert_eq!(
            headers.get("content-type"),
            Some("text/event-stream; charset=utf-8")
        );
        assert_eq!(headers.get("cache-control"), Some("no-cache"));
        assert_eq!(headers.get("transfer-encoding"), Some("chunked"));
        let first = client.read_until(b"data: one\n\n");
        assert!(String::from_utf8_lossy(&first).contains("retry: 1500\n\n"));
        assert!(String::from_utf8_lossy(&first).contains("id: 1\ndata: one\n\n"));
        acknowledged.store(true, Ordering::SeqCst);
        let rest = client.read_until(b"0\r\n\r\n");
        let text = String::from_utf8_lossy(&rest).into_owned();
        assert!(text.contains(": keep-alive\n\n"), "{text:?}");
        assert!(
            text.contains("event: update\ndata: line a\ndata: line b\ndata: line c\n\n"),
            "{text:?}"
        );
        assert!(text.contains("event: done\ndata: \n\n"), "{text:?}");
    }

    #[test]
    fn event_fields_cannot_smuggle_line_breaks() {
        let server = Running::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.start_sse()?;
                assert!(response.send_event(Some("a\nb"), "x", None).is_err());
                assert!(response.send_event(None, "x", Some("1\r2")).is_err());
                assert!(response.send_event(None, "x", Some("1\u{0}2")).is_err());
                response.send_event(None, "ok", None)
            },
        );
        let mut client = server.client();
        client.send(&get("/events"));
        let reply = client.read_reply();
        assert_eq!(reply.text(), "data: ok\n\n");
    }

    #[test]
    fn head_requests_get_the_headers_of_the_body_they_would_have() {
        let server = Running::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send("0123456789")
            },
        );
        let mut client = server.client();
        client.send(b"HEAD /h HTTP/1.1\r\nHost: t\r\n\r\n");
        let (status, headers) = client.read_head();
        assert_eq!((status, headers.get("content-length")), (200, Some("10")));
        client.send(b"GET /h HTTP/1.1\r\nHost: t\r\n\r\n");
        assert_eq!(client.read_reply().text(), "0123456789");
    }

    #[test]
    fn statuses_without_a_body_carry_no_framing_fields() {
        let server = Running::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.status(204);
                response.send("ignored")
            },
        );
        let mut client = server.client();
        client.send(b"GET /n HTTP/1.1\r\nHost: t\r\n\r\nGET /n HTTP/1.1\r\nHost: t\r\n\r\n");
        for _ in 0..2 {
            let (status, headers) = client.read_head();
            assert_eq!(status, 204);
            assert!(!headers.contains("content-length") && !headers.contains("transfer-encoding"));
        }
    }

    #[test]
    fn malformed_requests_are_answered_with_the_right_4xx_and_5xx() {
        let server = Running::start(hello);
        let cases: [(&[u8], u16); 12] = [
            (b"GARBAGE\r\n\r\n", 400),
            (b"GET /a b HTTP/1.1\r\n\r\n", 400),
            (b"GET / HTTP/2.0\r\nHost: t\r\n\r\n", 505),
            (b"GET / FTP/1.1\r\n\r\n", 400),
            (b"GET nope HTTP/1.1\r\n\r\n", 400),
            (b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n", 400),
            (b"GET / HTTP/1.1\r\nno-colon\r\n\r\n", 400),
            (b"GET / HTTP/1.1\r\nA: b\r\n folded\r\n\r\n", 400),
            (b"POST / HTTP/1.1\r\nContent-Length: x\r\n\r\n", 400),
            (
                b"POST / HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n",
                400,
            ),
            (
                b"POST / HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
                501,
            ),
            (b"GET / HTTP/1.1\r\nA: b\x00c\r\n\r\n", 400),
        ];
        for (request, status) in cases {
            let mut client = server.client();
            client.send(request);
            let reply = client.read_reply();
            assert_eq!(
                reply.status,
                status,
                "{:?}",
                String::from_utf8_lossy(request)
            );
            assert!(client.is_closed());
        }
    }

    #[test]
    fn header_limits_answer_431() {
        let limits = ServerLimits {
            max_header_bytes: 256,
            max_header_count: 4,
            ..ServerLimits::default()
        };
        let server = Running::with_limits(hello, limits);
        let mut client = server.client();
        client.send(format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(400)).as_bytes());
        assert_eq!(client.read_reply().status, 431);
        let mut client = server.client();
        client.send(b"GET / HTTP/1.1\r\nA: 1\r\nB: 2\r\nC: 3\r\nD: 4\r\nE: 5\r\n\r\n");
        assert_eq!(client.read_reply().status, 431);
        let mut client = server.client();
        client.send(b"GET / HTTP/1.1\r\nA: 1\r\nB: 2\r\nConnection: close\r\n\r\n");
        assert_eq!(client.read_reply().status, 200);
    }

    #[test]
    fn a_slow_head_is_answered_with_408_and_an_idle_connection_is_closed() {
        let limits = ServerLimits {
            header_timeout: Duration::from_millis(60),
            idle_timeout: Duration::from_millis(60),
            ..ServerLimits::default()
        };
        let server = Running::with_limits(hello, limits);
        let mut client = server.client();
        client.send(b"GET / HTTP/1.1\r\nHost: t\r\n");
        assert_eq!(client.read_reply().status, 408);
        let mut idle = server.client();
        assert!(idle.is_closed());
        let mut client = server.client();
        client.send(b"GET /k HTTP/1.1\r\nHost: t\r\n\r\n");
        assert_eq!(client.read_reply().status, 200);
        assert!(client.is_closed(), "the keep-alive connection idles out");
    }

    #[test]
    fn handler_failures_become_500_and_never_stop_the_server() {
        let server = Running::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| match request
                .path()
            {
                "/err" => Err(NetError::Io(io::Error::other("boom"))),
                "/bad" => Err(NetError::Protocol("nope".into())),
                "/panic" => panic!("handler panic"),
                "/silent" => Ok(()),
                "/late" => {
                    response.start_stream()?;
                    response.write_chunk(b"partial")?;
                    Err(NetError::Io(io::Error::other("late failure")))
                }
                _ => response.send_text("fine"),
            },
        );
        for (path, status) in [
            ("/err", 500),
            ("/bad", 400),
            ("/panic", 500),
            ("/silent", 500),
        ] {
            let mut client = server.client();
            client.send(&get(path));
            let reply = client.read_reply();
            assert_eq!(reply.status, status, "{path}");
            assert!(
                !reply.text().contains("boom"),
                "internal errors are not echoed"
            );
        }
        let mut client = server.client();
        client.send(&get("/late"));
        let (status, _) = client.read_head();
        assert_eq!(status, 200);
        assert!(client.read_to_close().windows(7).any(|w| w == b"partial"));
        let mut client = server.client();
        client.send(&get("/ok"));
        assert_eq!(client.read_reply().text(), "fine");
    }

    #[test]
    fn an_unread_small_body_does_not_break_keep_alive() {
        let server = Running::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send_text("ignored the body")
            },
        );
        let mut client = server.client();
        client.send(
            b"POST /p HTTP/1.1\r\nHost: t\r\nContent-Length: 5\r\n\r\nabcde\
              GET /q HTTP/1.1\r\nHost: t\r\n\r\n",
        );
        assert_eq!(client.read_reply().status, 200);
        assert_eq!(client.read_reply().status, 200);
    }

    #[test]
    fn connections_over_the_limit_are_answered_with_503() {
        let limits = ServerLimits {
            max_connections: 1,
            ..ServerLimits::default()
        };
        let server = Running::with_limits(hello, limits);
        let mut first = server.client();
        first.send(b"GET /a HTTP/1.1\r\nHost: t\r\n\r\n");
        assert_eq!(first.read_reply().status, 200);
        let mut second = server.client();
        second.send(b"GET /b HTTP/1.1\r\nHost: t\r\n\r\n");
        assert_eq!(second.read_reply().status, 503);
        drop(first);
        let started = Instant::now();
        loop {
            let mut third = server.client();
            third.send(&get("/c"));
            if third.read_reply().status == 200 {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "the slot was never released"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn serve_stops_within_200_ms_with_an_idle_connection_a_blocked_handler_and_a_half_sent_head() {
        let entered = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&entered);
        let mut server = Running::start(
            move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                if request.path() == "/block" {
                    flag.store(true, Ordering::SeqCst);
                    request.cancel().wait(Duration::from_secs(30));
                    return Err(NetError::Cancelled(CancelReason::Shutdown));
                }
                response.send_text("ok")
            },
        );
        let mut idle = server.client();
        idle.send(b"GET /ok HTTP/1.1\r\nHost: t\r\n\r\n");
        assert_eq!(idle.read_reply().status, 200);
        let mut blocked = server.client();
        blocked.send(b"GET /block HTTP/1.1\r\nHost: t\r\n\r\n");
        let mut half = server.client();
        half.send(b"GET /half HTTP/1.1\r\nHo");
        let started = Instant::now();
        while !entered.load(Ordering::SeqCst) {
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "the handler never started"
            );
            thread::sleep(Duration::from_millis(2));
        }
        let (elapsed, result) = server.stop();
        assert!(
            matches!(result, Err(NetError::Cancelled(CancelReason::User))),
            "{result:?}"
        );
        assert!(
            elapsed < Duration::from_millis(200),
            "stopped after {elapsed:?}"
        );
        assert!(idle.is_closed() && blocked.is_closed() && half.is_closed());
        assert!(
            TcpStream::connect(server.addr).is_err(),
            "the listener is closed"
        );
    }

    #[test]
    fn serving_with_an_already_cancelled_token_returns_at_once() {
        let server = Server::bind("127.0.0.1:0").expect("bind");
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let started = Instant::now();
        let result = server.serve(hello, &cancel);
        assert!(matches!(
            result,
            Err(NetError::Cancelled(CancelReason::Shutdown))
        ));
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn binding_a_taken_port_reports_the_address_in_use() {
        let first = Server::bind("127.0.0.1:0").expect("bind");
        let err = Server::bind(first.local_addr()).expect_err("port in use");
        assert_eq!(err.code(), "EADDRINUSE");
    }

    #[test]
    fn absolute_form_targets_and_the_asterisk_form_are_split_correctly() {
        assert_eq!(
            split_target("/a?b=1#f"),
            ("/a".to_string(), Some("b=1".to_string()))
        );
        assert_eq!(
            split_target("http://h:80/x/y?q"),
            ("/x/y".to_string(), Some("q".to_string()))
        );
        assert_eq!(split_target("http://h"), ("/".to_string(), None));
        assert_eq!(split_target("*"), ("*".to_string(), None));
    }

    #[test]
    fn the_reason_phrases_cover_what_the_server_sends() {
        for status in [200, 204, 400, 404, 408, 413, 431, 500, 501, 503, 505] {
            assert!(!reason_phrase(status).is_empty(), "{status}");
        }
        assert_eq!(reason_phrase(799), "");
    }
}
