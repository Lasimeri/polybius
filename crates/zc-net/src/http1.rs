//! HTTP/1.1 on a byte stream: the controlled connection, the request encoder, the response
//! parser and the chunked-transfer decoder.
//!
//! The port has no TypeScript file for this: it replaces undici's HTTP/1.1 client (Node's `fetch`)
//! and the `http` module that `adapters/src/network/proxy-fetch.ts` drives. What it implements:
//! the status line and headers (with limits), `Content-Length`, chunked transfer coding with
//! trailers, close-delimited bodies, interim `1xx` answers (`100 Continue` is skipped, `101` is
//! returned), keep-alive rules, and a request writer with header validation.
//!
//! Cancellation and timeouts: every blocking read or write of a [`Conn`] goes through the
//! request's [`Ctl`]. A tripped `Ctl` (cancel token fired, connect, idle or total timeout
//! expired) shuts the socket down, which wakes the blocked call; the error of that call is then
//! reported as `Cancelled` or `Timeout`, never as a network failure.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use zc_rt::poll::Waker;
use zc_rt::{CancelGuard, CancelReason, CancelToken, Clock, Scheduled};

use crate::error::{NetError, NetResult, Phase};
use crate::headers::{Headers, is_token_byte, is_valid_name};
use crate::tls::classify_io_error;

/// A connected byte stream that the client can read, write and interrupt.
pub trait Io: Read + Write + Send + 'static {
    /// The TCP socket underneath (shutting it down wakes a blocked read or write).
    fn socket(&self) -> &TcpStream;
}

impl Io for TcpStream {
    fn socket(&self) -> &TcpStream {
        self
    }
}

impl Io for Box<dyn Io> {
    fn socket(&self) -> &TcpStream {
        (**self).socket()
    }
}

/// Size limits of the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Status line plus headers, in bytes.
    pub max_head_bytes: usize,
    /// Number of header fields.
    pub max_headers: usize,
    /// One chunk-size line.
    pub max_line_bytes: usize,
    /// All trailer fields together, in bytes.
    pub max_trailer_bytes: usize,
    /// Interim (`1xx`) responses skipped before the final one.
    pub max_interim: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_head_bytes: 64 * 1024,
            max_headers: 256,
            max_line_bytes: 8 * 1024,
            max_trailer_bytes: 16 * 1024,
            max_interim: 16,
        }
    }
}

// ---- the control block of one request ----

/// What stopped a request.
#[derive(Debug, Clone)]
pub(crate) enum Trip {
    Cancelled(CancelReason),
    Timeout(Phase),
}

impl Trip {
    fn to_error(&self) -> NetError {
        match self {
            Trip::Cancelled(reason) => NetError::Cancelled(reason.clone()),
            Trip::Timeout(phase) => NetError::Timeout(*phase),
        }
    }
}

struct CtlInner {
    trip: Option<Trip>,
    socket: Option<TcpStream>,
    waker: Option<Arc<Waker>>,
    phase: Phase,
    idle_limit: Option<Duration>,
    watching: bool,
    last_ms: u64,
    idle_timer: Option<Scheduled>,
}

/// The cancellation and timeout hub of one request (redirects and the response body included).
///
/// Sources of a stop: the caller's cancel token ([`Ctl::link`]), the connect and total deadlines
/// ([`Ctl::schedule_trip`]) and the idle watchdog ([`Ctl::begin_wait`]). The first stop wins; it
/// shuts down the attached socket, wakes a connect loop through its [`Waker`] and cancels the
/// local token ([`Ctl::token`]) that DNS and proxy handshakes wait on.
pub(crate) struct Ctl {
    me: Weak<Ctl>,
    clock: Arc<dyn Clock>,
    local: CancelToken,
    inner: Mutex<CtlInner>,
}

impl Ctl {
    /// A control block that times out a wait after `idle_limit` without progress.
    pub(crate) fn new(clock: Arc<dyn Clock>, idle_limit: Option<Duration>) -> Arc<Ctl> {
        Arc::new_cyclic(|me| Ctl {
            me: me.clone(),
            clock,
            local: CancelToken::new(),
            inner: Mutex::new(CtlInner {
                trip: None,
                socket: None,
                waker: None,
                phase: Phase::Connect,
                idle_limit,
                watching: false,
                last_ms: 0,
                idle_timer: None,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, CtlInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A token that is cancelled when the request is stopped (for any reason).
    pub(crate) fn token(&self) -> CancelToken {
        self.local.clone()
    }

    /// Stops the request; the first stop wins and later ones are ignored.
    pub(crate) fn trip(&self, trip: Trip) {
        let (socket, waker) = {
            let mut inner = self.lock();
            if inner.trip.is_some() {
                return;
            }
            inner.trip = Some(trip.clone());
            inner.idle_timer = None;
            (inner.socket.take(), inner.waker.clone())
        };
        if let Some(socket) = socket {
            // The socket may already be closed by the peer; that is not an error here.
            let _ = socket.shutdown(Shutdown::Both);
        }
        if let Some(waker) = waker {
            waker.wake();
        }
        self.local.cancel(match &trip {
            Trip::Cancelled(reason) => reason.clone(),
            Trip::Timeout(_) => CancelReason::Timeout,
        });
    }

    /// The error of the stop, when the request was stopped.
    pub(crate) fn tripped(&self) -> Option<NetError> {
        self.lock().trip.as_ref().map(Trip::to_error)
    }

    /// `Err` when the request was stopped.
    pub(crate) fn check(&self) -> NetResult<()> {
        match self.tripped() {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    /// Replaces an error that was caused by a stop (a closed socket, a cancelled DNS wait) by
    /// the stop itself.
    pub(crate) fn reclassify(&self, err: NetError) -> NetError {
        self.tripped().unwrap_or(err)
    }

    /// Registers the socket that a stop shuts down (a clone of it is kept).
    pub(crate) fn attach(&self, socket: &TcpStream) -> NetResult<()> {
        let clone = socket.try_clone()?;
        let mut inner = self.lock();
        if inner.trip.is_some() {
            drop(inner);
            let _ = clone.shutdown(Shutdown::Both);
            return self.check();
        }
        inner.socket = Some(clone);
        Ok(())
    }

    /// Registers the waker of a connect loop (`None` removes it).
    pub(crate) fn set_waker(&self, waker: Option<Arc<Waker>>) {
        self.lock().waker = waker;
    }

    /// Labels what the request is doing now (the phase of a timeout that fires without its own).
    pub(crate) fn set_phase(&self, phase: Phase) {
        self.lock().phase = phase;
    }

    fn phase(&self) -> Phase {
        self.lock().phase
    }

    /// Stops the request when `token` is cancelled; dropping the guard removes the link.
    pub(crate) fn link(&self, token: &CancelToken) -> CancelGuard {
        let weak = self.me.clone();
        token.on_cancel(move |reason| {
            if let Some(ctl) = weak.upgrade() {
                ctl.trip(Trip::Cancelled(reason.clone()));
            }
        })
    }

    /// Stops the request with a timeout after `after` on the clock. `phase` names it; `None`
    /// uses the phase the request is in when the timer fires. Dropping the handle cancels it.
    pub(crate) fn schedule_trip(&self, after: Duration, phase: Option<Phase>) -> Scheduled {
        let weak = self.me.clone();
        self.clock.schedule(
            after,
            Box::new(move || {
                if let Some(ctl) = weak.upgrade() {
                    let phase = phase.unwrap_or_else(|| ctl.phase());
                    ctl.trip(Trip::Timeout(phase));
                }
            }),
        )
    }

    /// Starts an I/O wait: the idle watchdog times it out after the idle limit.
    ///
    /// One timer serves all waits: it re-arms itself for the rest of the limit when it fires and
    /// the last wait began later, so a fast stream costs no timer operation per read.
    pub(crate) fn begin_wait(&self, phase: Phase) {
        let mut inner = self.lock();
        inner.phase = phase;
        inner.watching = true;
        inner.last_ms = self.clock.now_ms();
        if inner.idle_timer.is_none()
            && inner.trip.is_none()
            && let Some(limit) = inner.idle_limit
        {
            inner.idle_timer = Some(self.schedule_idle(limit));
        }
    }

    /// Ends an I/O wait (the idle watchdog stops counting).
    pub(crate) fn end_wait(&self) {
        self.lock().watching = false;
    }

    fn schedule_idle(&self, after: Duration) -> Scheduled {
        let weak = self.me.clone();
        self.clock.schedule(
            after,
            Box::new(move || {
                if let Some(ctl) = weak.upgrade() {
                    ctl.idle_fire();
                }
            }),
        )
    }

    fn idle_fire(&self) {
        let timed_out = {
            let mut inner = self.lock();
            inner.idle_timer = None;
            if inner.trip.is_some() || !inner.watching {
                return;
            }
            let Some(limit) = inner.idle_limit else {
                return;
            };
            let limit_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
            let elapsed = self.clock.now_ms().saturating_sub(inner.last_ms);
            if elapsed >= limit_ms {
                Some(inner.phase)
            } else {
                inner.idle_timer =
                    Some(self.schedule_idle(Duration::from_millis(limit_ms - elapsed)));
                None
            }
        };
        if let Some(phase) = timed_out {
            self.trip(Trip::Timeout(phase));
        }
    }

    /// Runs a blocking I/O operation under the watchdog. A failure after a stop is the stop.
    pub(crate) fn io<T>(
        &self,
        phase: Phase,
        mut op: impl FnMut() -> io::Result<T>,
    ) -> NetResult<T> {
        self.check()?;
        self.begin_wait(phase);
        let result = loop {
            match op() {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                other => break other,
            }
        };
        self.end_wait();
        match result {
            Ok(value) => Ok(value),
            Err(err) => Err(self.tripped().unwrap_or_else(|| classify_io_error(err))),
        }
    }

    /// Detaches the socket and stops the watchdog: the request is over.
    pub(crate) fn finish(&self) {
        let mut inner = self.lock();
        inner.socket = None;
        inner.waker = None;
        inner.watching = false;
        inner.idle_timer = None;
    }
}

// ---- the buffered connection ----

const INITIAL_BUFFER: usize = 16 * 1024;
const MAX_BUFFER: usize = 4 * 1024 * 1024;

/// A connection with a read buffer; the unit that the client pool keeps.
pub struct Conn {
    io: Box<dyn Io>,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    ctl: Option<Arc<Ctl>>,
    phase: Phase,
    total_read: u64,
}

impl Conn {
    /// Wraps a connected stream.
    pub fn new(io: Box<dyn Io>) -> Conn {
        Conn {
            io,
            buf: vec![0; INITIAL_BUFFER],
            start: 0,
            end: 0,
            ctl: None,
            phase: Phase::Headers,
            total_read: 0,
        }
    }

    /// The TCP socket underneath.
    pub fn socket(&self) -> &TcpStream {
        self.io.socket()
    }

    /// Puts the connection under the control of a request (`None` releases it).
    pub(crate) fn set_ctl(&mut self, ctl: Option<Arc<Ctl>>) {
        self.ctl = ctl;
    }

    /// Labels what the next waits on this connection are (for timeouts).
    pub(crate) fn set_phase(&mut self, phase: Phase) {
        self.phase = phase;
    }

    /// Total bytes read from the stream since the connection was created.
    pub fn total_read(&self) -> u64 {
        self.total_read
    }

    /// The bytes read from the stream and not yet consumed.
    pub fn buffered(&self) -> &[u8] {
        &self.buf[self.start..self.end]
    }

    /// Marks `count` buffered bytes as consumed.
    pub fn consume(&mut self, count: usize) {
        self.start = (self.start + count).min(self.end);
    }

    fn guarded<T>(
        ctl: Option<&Arc<Ctl>>,
        phase: Phase,
        op: impl FnMut() -> io::Result<T>,
    ) -> NetResult<T> {
        match ctl {
            Some(ctl) => ctl.io(phase, op),
            None => {
                let mut op = op;
                loop {
                    match op() {
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Ok(value) => return Ok(value),
                        Err(err) => return Err(classify_io_error(err)),
                    }
                }
            }
        }
    }

    /// Reads more bytes into the buffer; `Ok(0)` is the end of the stream.
    pub fn fill(&mut self) -> NetResult<usize> {
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
        }
        if self.end == self.buf.len() {
            if self.start > 0 {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            } else {
                let grown = (self.buf.len() * 2).min(MAX_BUFFER);
                if grown == self.buf.len() {
                    return Err(NetError::Protocol("the read buffer is full".to_string()));
                }
                self.buf.resize(grown, 0);
            }
        }
        let (io, buf, end) = (&mut self.io, &mut self.buf, self.end);
        let count = Self::guarded(self.ctl.as_ref(), self.phase, || io.read(&mut buf[end..]))?;
        if count == 0
            && let Some(ctl) = &self.ctl
        {
            ctl.check()?;
        }
        self.end += count;
        self.total_read += count as u64;
        Ok(count)
    }

    /// Reads into `out`: buffered bytes first, then the stream. `Ok(0)` is the end of the stream.
    pub fn read(&mut self, out: &mut [u8]) -> NetResult<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.start == self.end {
            if out.len() >= INITIAL_BUFFER {
                let io = &mut self.io;
                let count = Self::guarded(self.ctl.as_ref(), self.phase, || io.read(out))?;
                if count == 0
                    && let Some(ctl) = &self.ctl
                {
                    ctl.check()?;
                }
                self.total_read += count as u64;
                return Ok(count);
            }
            if self.fill()? == 0 {
                return Ok(0);
            }
        }
        let count = out.len().min(self.end - self.start);
        out[..count].copy_from_slice(&self.buf[self.start..self.start + count]);
        self.start += count;
        Ok(count)
    }

    /// Writes all of `data` and flushes (a TLS stream sends its records on flush).
    pub fn write_all(&mut self, data: &[u8]) -> NetResult<()> {
        let io = &mut self.io;
        Self::guarded(self.ctl.as_ref(), Phase::Request, || {
            io.write_all(data)?;
            io.flush()
        })
    }

    /// True when an idle connection can be used again: nothing buffered, and the peer has
    /// neither closed the connection nor sent unexpected bytes (checked with a non-blocking peek
    /// of the socket).
    pub fn looks_alive(&self) -> bool {
        if self.start != self.end {
            return false;
        }
        let socket = self.io.socket();
        if socket.set_nonblocking(true).is_err() {
            return false;
        }
        let mut probe = [0u8; 1];
        let alive = matches!(socket.peek(&mut probe), Err(ref err) if err.kind() == io::ErrorKind::WouldBlock);
        // A socket that cannot be switched back to blocking mode is useless either way.
        let restored = socket.set_nonblocking(false).is_ok();
        alive && restored
    }

    /// Turns the connection into a plain duplex stream after a `101` answer; bytes that were
    /// already buffered are delivered first.
    pub(crate) fn into_upgraded(self) -> Upgraded {
        Upgraded {
            pending: self.buf[self.start..self.end].to_vec(),
            pos: 0,
            io: self.io,
        }
    }
}

/// The connection after `101 Switching Protocols` (WebSocket): reads deliver the bytes that
/// arrived with the response head first.
pub struct Upgraded {
    io: Box<dyn Io>,
    pending: Vec<u8>,
    pos: usize,
}

impl std::fmt::Debug for Upgraded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upgraded")
            .field("buffered", &(self.pending.len() - self.pos))
            .finish()
    }
}

impl Read for Upgraded {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos < self.pending.len() {
            let count = out.len().min(self.pending.len() - self.pos);
            out[..count].copy_from_slice(&self.pending[self.pos..self.pos + count]);
            self.pos += count;
            return Ok(count);
        }
        self.io.read(out)
    }
}

impl Write for Upgraded {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.io.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.io.flush()
    }
}

impl Io for Upgraded {
    fn socket(&self) -> &TcpStream {
        self.io.socket()
    }
}

// ---- requests ----

/// Encodes a request (head and body) for the wire. `headers` must carry `Host`; the encoder
/// writes it first, drops any `Content-Length` and writes the true one (a body, or a method that
/// carries one, gets it).
pub fn encode_request(
    method: &str,
    target: &str,
    headers: &Headers,
    body: &[u8],
) -> NetResult<Vec<u8>> {
    if !is_valid_name(method) {
        return Err(NetError::Protocol(format!(
            "invalid request method: {method:?}"
        )));
    }
    if target.is_empty() || target.bytes().any(|byte| byte <= b' ' || byte == 0x7f) {
        // RECORDED DEVIATION: the text is the port's own (the original's was not read); it leaves
        // the content of the query out, because no error text may carry a key or a token.
        return Err(NetError::Protocol(format!(
            "invalid request target: {:?}",
            crate::url::cut_at_query(target)
        )));
    }
    headers.validate()?;
    if headers.contains("transfer-encoding") {
        return Err(NetError::Unsupported(
            "Transfer-Encoding request headers are not supported (bodies are sent with Content-Length)"
                .to_string(),
        ));
    }
    let host = headers
        .get("host")
        .ok_or_else(|| NetError::Protocol("the request has no Host header".to_string()))?;
    let mut out = Vec::with_capacity(256 + body.len());
    out.extend_from_slice(method.as_bytes());
    out.push(b' ');
    out.extend_from_slice(target.as_bytes());
    out.extend_from_slice(b" HTTP/1.1\r\nHost: ");
    out.extend_from_slice(host.as_bytes());
    out.extend_from_slice(b"\r\n");
    for (name, value) in headers.iter() {
        if name.eq_ignore_ascii_case("host") || name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(value.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    let carries_body = matches!(
        method.to_ascii_uppercase().as_str(),
        "POST" | "PUT" | "PATCH"
    );
    if !body.is_empty() || carries_body {
        out.extend_from_slice(format!("Content-Length: {}\r\n", body.len()).as_bytes());
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
    Ok(out)
}

// ---- responses ----

/// A parsed status line and header block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseHead {
    /// The minor version of `HTTP/1.x`.
    pub minor: u8,
    /// The status code (100 to 999).
    pub status: u16,
    /// The reason phrase (may be empty).
    pub reason: String,
    /// The header fields.
    pub headers: Headers,
}

/// How the body of a response is delimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// No body (HEAD, 1xx, 204, 304).
    NoBody,
    /// `Content-Length` bytes.
    Length(u64),
    /// Chunked transfer coding.
    Chunked,
    /// Until the peer closes the connection.
    UntilClose,
}

fn protocol(text: impl Into<String>) -> NetError {
    NetError::Protocol(text.into())
}

fn closed_early(text: &str) -> NetError {
    NetError::Io(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        text.to_string(),
    ))
}

/// Finds the end of a header block: the offset just after the blank line.
fn find_head_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            match (bytes.get(index + 1), bytes.get(index + 2)) {
                (Some(b'\n'), _) => return Some(index + 2),
                (Some(b'\r'), Some(b'\n')) => return Some(index + 3),
                _ => {}
            }
        }
        index += 1;
    }
    None
}

fn trim_ows(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && matches!(bytes[start], b' ' | b'\t') {
        start += 1;
    }
    while end > start && matches!(bytes[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    &bytes[start..end]
}

fn parse_head(block: &[u8], limits: &Limits) -> NetResult<ResponseHead> {
    let mut lines = block
        .split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let status_line = lines
        .next()
        .ok_or_else(|| protocol("empty response head"))?;
    if status_line.len() < 12 || !status_line.starts_with(b"HTTP/1.") || status_line[8] != b' ' {
        return Err(protocol(format!(
            "invalid status line: {:?}",
            String::from_utf8_lossy(&status_line[..status_line.len().min(80)])
        )));
    }
    let minor = match status_line[7] {
        b'0' => 0,
        b'1' => 1,
        other => {
            return Err(protocol(format!(
                "unsupported HTTP version 1.{}",
                char::from(other)
            )));
        }
    };
    let digits = &status_line[9..12];
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(protocol("the status code is not a number"));
    }
    let status = digits
        .iter()
        .fold(0u16, |acc, digit| acc * 10 + u16::from(digit - b'0'));
    if status < 100 {
        return Err(protocol(format!("invalid status code {status}")));
    }
    let reason = match status_line.get(12) {
        None => String::new(),
        Some(b' ') => String::from_utf8_lossy(trim_ows(&status_line[13..])).into_owned(),
        Some(_) => {
            return Err(protocol(
                "invalid status line: no space after the status code",
            ));
        }
    };
    let mut headers = Headers::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if matches!(line[0], b' ' | b'\t') {
            return Err(protocol(
                "obsolete line folding in a response header is not accepted",
            ));
        }
        let colon = line
            .iter()
            .position(|&byte| byte == b':')
            .ok_or_else(|| protocol("a header line has no colon"))?;
        let name = &line[..colon];
        if name.is_empty() || !name.iter().all(|&byte| is_token_byte(byte)) {
            return Err(protocol(format!(
                "invalid header name: {:?}",
                String::from_utf8_lossy(name)
            )));
        }
        let value = trim_ows(&line[colon + 1..]);
        if value
            .iter()
            .any(|&byte| byte == 0 || byte == b'\r' || (byte < 0x20 && byte != b'\t'))
        {
            return Err(protocol("a header value contains a control character"));
        }
        if headers.len() >= limits.max_headers {
            return Err(protocol(format!(
                "more than {} response headers",
                limits.max_headers
            )));
        }
        headers.append(
            String::from_utf8_lossy(name).into_owned(),
            String::from_utf8_lossy(value).into_owned(),
        );
    }
    Ok(ResponseHead {
        minor,
        status,
        reason,
        headers,
    })
}

fn read_one_head(conn: &mut Conn, limits: &Limits) -> NetResult<ResponseHead> {
    let mut from = 0;
    let mut blank_lines = 0;
    loop {
        let data = conn.buffered();
        let blank = if data.starts_with(b"\r\n") {
            2
        } else if data.starts_with(b"\n") {
            1
        } else {
            0
        };
        if blank > 0 {
            blank_lines += 1;
            if blank_lines > 8 {
                return Err(protocol("too many empty lines before the status line"));
            }
            conn.consume(blank);
            continue;
        }
        if let Some(total) = find_head_end(data, from) {
            let head = parse_head(&data[..total], limits)?;
            conn.consume(total);
            return Ok(head);
        }
        if data.len() > limits.max_head_bytes {
            return Err(protocol(format!(
                "the response head is larger than {} bytes",
                limits.max_head_bytes
            )));
        }
        from = data.len().saturating_sub(2);
        if conn.fill()? == 0 {
            return Err(closed_early(
                "the connection closed before a complete response head arrived",
            ));
        }
    }
}

/// Reads the head of the final response: interim `1xx` answers other than `101` are skipped.
pub fn read_response_head(conn: &mut Conn, limits: &Limits) -> NetResult<ResponseHead> {
    let mut interim = 0;
    loop {
        let head = read_one_head(conn, limits)?;
        if (100..200).contains(&head.status) && head.status != 101 {
            interim += 1;
            if interim > limits.max_interim {
                return Err(protocol("too many interim responses"));
            }
            continue;
        }
        return Ok(head);
    }
}

/// How the body that follows `head` is delimited (RFC 9112 section 6.3).
pub fn framing(method: &str, head: &ResponseHead) -> NetResult<Framing> {
    let status = head.status;
    if method.eq_ignore_ascii_case("HEAD")
        || (100..200).contains(&status)
        || status == 204
        || status == 304
    {
        return Ok(Framing::NoBody);
    }
    let codings = head.headers.tokens("transfer-encoding");
    if !codings.is_empty() {
        return Ok(if codings.last().map(String::as_str) == Some("chunked") {
            Framing::Chunked
        } else {
            Framing::UntilClose
        });
    }
    match head.headers.content_length()? {
        Some(length) => Ok(Framing::Length(length)),
        None => Ok(Framing::UntilClose),
    }
}

/// True when the connection may be used for another request after this response.
pub fn keep_alive(head: &ResponseHead) -> bool {
    let tokens = head.headers.tokens("connection");
    if tokens.iter().any(|token| token == "close") {
        return false;
    }
    if head.minor == 0 {
        return tokens.iter().any(|token| token == "keep-alive");
    }
    true
}

/// The content or transfer codings of the body that this client cannot decode (it asks for
/// `identity`), as a comma-separated list; `None` when the body can be read as it is.
pub fn unsupported_coding(head: &ResponseHead) -> Option<String> {
    let mut found: Vec<String> = head
        .headers
        .tokens("content-encoding")
        .into_iter()
        .filter(|coding| coding != "identity")
        .collect();
    found.extend(
        head.headers
            .tokens("transfer-encoding")
            .into_iter()
            .filter(|coding| coding != "chunked" && coding != "identity"),
    );
    if found.is_empty() {
        None
    } else {
        Some(found.join(", "))
    }
}

// ---- chunked transfer coding ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChunkState {
    Size,
    Data(u64),
    DataEnd,
    Trailers,
    Done,
}

/// Decodes a chunked body incrementally from a [`Conn`].
#[derive(Debug)]
pub struct ChunkDecoder {
    state: ChunkState,
    trailers: Headers,
    trailer_bytes: usize,
}

impl Default for ChunkDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads one line (without its terminator) from the connection.
fn read_line(conn: &mut Conn, max: usize) -> NetResult<Vec<u8>> {
    loop {
        let data = conn.buffered();
        if let Some(newline) = data.iter().position(|&byte| byte == b'\n') {
            let line = data[..newline]
                .strip_suffix(b"\r")
                .unwrap_or(&data[..newline])
                .to_vec();
            conn.consume(newline + 1);
            return Ok(line);
        }
        if data.len() > max {
            return Err(protocol(format!(
                "a line of the chunked body is longer than {max} bytes"
            )));
        }
        if conn.fill()? == 0 {
            return Err(closed_early("the connection closed inside a chunked body"));
        }
    }
}

fn parse_chunk_size(line: &[u8]) -> NetResult<u64> {
    let size_part = line.split(|&byte| byte == b';').next().unwrap_or(line);
    let digits = trim_ows(size_part);
    if digits.is_empty() || digits.len() > 16 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return Err(protocol(format!(
            "invalid chunk size: {:?}",
            String::from_utf8_lossy(line)
        )));
    }
    let mut size: u64 = 0;
    for &digit in digits {
        let value = char::from(digit).to_digit(16).unwrap_or(0);
        size = (size << 4) | u64::from(value);
    }
    Ok(size)
}

impl ChunkDecoder {
    /// A decoder at the start of a chunked body.
    pub fn new() -> Self {
        ChunkDecoder {
            state: ChunkState::Size,
            trailers: Headers::new(),
            trailer_bytes: 0,
        }
    }

    /// True once the last chunk and the trailers have been read.
    pub fn is_done(&self) -> bool {
        self.state == ChunkState::Done
    }

    /// Hands out the trailer fields (empty before the body is done).
    pub fn take_trailers(&mut self) -> Headers {
        std::mem::take(&mut self.trailers)
    }

    /// Decodes into `out` (which must not be empty): `Ok(n)` with `n > 0` data bytes, or `Ok(0)`
    /// when the body is complete. Blocks on the connection only when it needs more bytes.
    pub fn read(&mut self, conn: &mut Conn, out: &mut [u8], limits: &Limits) -> NetResult<usize> {
        loop {
            match self.state {
                ChunkState::Size => {
                    let line = read_line(conn, limits.max_line_bytes)?;
                    let size = parse_chunk_size(&line)?;
                    self.state = if size == 0 {
                        ChunkState::Trailers
                    } else {
                        ChunkState::Data(size)
                    };
                }
                ChunkState::Data(remaining) => {
                    let want = usize::try_from(remaining)
                        .unwrap_or(usize::MAX)
                        .min(out.len());
                    let count = conn.read(&mut out[..want])?;
                    if count == 0 {
                        return Err(closed_early("the connection closed inside a chunk"));
                    }
                    let left = remaining - count as u64;
                    self.state = if left == 0 {
                        ChunkState::DataEnd
                    } else {
                        ChunkState::Data(left)
                    };
                    return Ok(count);
                }
                ChunkState::DataEnd => {
                    let line = read_line(conn, limits.max_line_bytes)?;
                    if !line.is_empty() {
                        return Err(protocol("a chunk is not followed by a line break"));
                    }
                    self.state = ChunkState::Size;
                }
                ChunkState::Trailers => {
                    let line = read_line(conn, limits.max_line_bytes)?;
                    if line.is_empty() {
                        self.state = ChunkState::Done;
                        continue;
                    }
                    self.trailer_bytes += line.len() + 2;
                    if self.trailer_bytes > limits.max_trailer_bytes {
                        return Err(protocol("the chunked trailers are too large"));
                    }
                    let colon = line
                        .iter()
                        .position(|&byte| byte == b':')
                        .ok_or_else(|| protocol("a trailer line has no colon"))?;
                    let name = &line[..colon];
                    if name.is_empty() || !name.iter().all(|&byte| is_token_byte(byte)) {
                        return Err(protocol("invalid trailer name"));
                    }
                    self.trailers.append(
                        String::from_utf8_lossy(name).into_owned(),
                        String::from_utf8_lossy(trim_ows(&line[colon + 1..])).into_owned(),
                    );
                }
                ChunkState::Done => return Ok(0),
            }
        }
    }
}

/// Test helpers shared by the tests of this crate's client modules.
#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use std::collections::VecDeque;
    use std::net::{SocketAddr, TcpListener};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread::JoinHandle;
    use std::time::Instant;

    /// A stream that returns scripted chunks one `read` call at a time.
    pub(crate) struct ScriptedIo {
        chunks: VecDeque<Vec<u8>>,
        pub(crate) written: Vec<u8>,
        socket: TcpStream,
        _listener: TcpListener,
    }

    impl ScriptedIo {
        pub(crate) fn new(chunks: Vec<Vec<u8>>) -> ScriptedIo {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            // An empty chunk would read as the end of the stream, so it is not scripted.
            let chunks: VecDeque<Vec<u8>> = chunks
                .into_iter()
                .filter(|chunk| !chunk.is_empty())
                .collect();
            ScriptedIo {
                chunks,
                written: Vec::new(),
                socket,
                _listener: listener,
            }
        }
    }

    impl Read for ScriptedIo {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let Some(mut chunk) = self.chunks.pop_front() else {
                return Ok(0);
            };
            let count = out.len().min(chunk.len());
            out[..count].copy_from_slice(&chunk[..count]);
            if count < chunk.len() {
                chunk.drain(..count);
                self.chunks.push_front(chunk);
            }
            Ok(count)
        }
    }

    impl Write for ScriptedIo {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.written.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Io for ScriptedIo {
        fn socket(&self) -> &TcpStream {
            &self.socket
        }
    }

    pub(crate) fn scripted_conn(chunks: Vec<Vec<u8>>) -> Conn {
        Conn::new(Box::new(ScriptedIo::new(chunks)))
    }

    /// Splits `bytes` into `count` consecutive pieces of the given size (the last may be shorter).
    pub(crate) fn pieces(bytes: &[u8], size: usize) -> Vec<Vec<u8>> {
        bytes.chunks(size.max(1)).map(<[u8]>::to_vec).collect()
    }

    /// One accepted connection handed to a test script.
    pub(crate) struct Peer {
        pub(crate) stream: TcpStream,
        pub(crate) index: usize,
        pub(crate) stop: Arc<AtomicBool>,
    }

    impl Peer {
        /// Reads one request (head and `Content-Length` body); `None` when the client closed.
        pub(crate) fn read_request(&mut self) -> Option<(String, Vec<u8>)> {
            let mut data = Vec::new();
            let mut byte = [0u8; 1];
            let started = Instant::now();
            // A short read timeout lets the wait end when the server is stopped (the client may
            // still hold its end of the connection open).
            let _ = self
                .stream
                .set_read_timeout(Some(Duration::from_millis(10)));
            while !data.ends_with(b"\r\n\r\n") {
                match self.stream.read(&mut byte) {
                    Ok(0) => return None,
                    Ok(_) => data.push(byte[0]),
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        if self.stop.load(Ordering::SeqCst) {
                            return None;
                        }
                    }
                    Err(_) => return None,
                }
                if started.elapsed() > Duration::from_secs(5) {
                    return None;
                }
            }
            let head = String::from_utf8_lossy(&data).into_owned();
            let length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            let mut filled = 0;
            while filled < length {
                match self.stream.read(&mut body[filled..]) {
                    Ok(0) => return None,
                    Ok(count) => filled += count,
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        if self.stop.load(Ordering::SeqCst)
                            || started.elapsed() > Duration::from_secs(5)
                        {
                            return None;
                        }
                    }
                    Err(_) => return None,
                }
            }
            Some((head, body))
        }

        pub(crate) fn send(&mut self, bytes: &[u8]) {
            let _ = self.stream.write_all(bytes);
            let _ = self.stream.flush();
        }

        /// Waits until the client closes the connection or the test ends.
        pub(crate) fn hold_open(&mut self) {
            let _ = self.stream.set_read_timeout(Some(Duration::from_millis(5)));
            let mut sink = [0u8; 64];
            while !self.stop.load(Ordering::SeqCst) {
                match self.stream.read(&mut sink) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => return,
                }
            }
        }
    }

    /// A loopback server: every accepted connection runs the script on its own thread.
    pub(crate) struct TestServer {
        pub(crate) addr: SocketAddr,
        pub(crate) accepted: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
        acceptor: Option<JoinHandle<Vec<JoinHandle<()>>>>,
    }

    impl TestServer {
        pub(crate) fn start(script: impl Fn(Peer) + Send + Sync + 'static) -> TestServer {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let accepted = Arc::new(AtomicUsize::new(0));
            let stop = Arc::new(AtomicBool::new(false));
            let script = Arc::new(script);
            let (count, halt) = (accepted.clone(), stop.clone());
            let acceptor = std::thread::spawn(move || {
                let mut handlers = Vec::new();
                while let Ok((stream, _)) = listener.accept() {
                    if halt.load(Ordering::SeqCst) {
                        break;
                    }
                    let index = count.fetch_add(1, Ordering::SeqCst);
                    let (script, stop) = (script.clone(), halt.clone());
                    handlers.push(std::thread::spawn(move || {
                        script(Peer {
                            stream,
                            index,
                            stop,
                        })
                    }));
                }
                handlers
            });
            TestServer {
                addr,
                accepted,
                stop,
                acceptor: Some(acceptor),
            }
        }

        pub(crate) fn url(&self, path: &str) -> crate::url::Url {
            crate::url::Url::parse(&format!("http://127.0.0.1:{}{path}", self.addr.port())).unwrap()
        }

        pub(crate) fn accepted(&self) -> usize {
            self.accepted.load(Ordering::SeqCst)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            // One last connection unblocks the accept loop so that the acceptor can end.
            let _ = TcpStream::connect(self.addr);
            if let Some(acceptor) = self.acceptor.take()
                && let Ok(handlers) = acceptor.join()
            {
                for handler in handlers {
                    let _ = handler.join();
                }
            }
        }
    }

    pub(crate) fn response(status_line: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {status_line}\r\n").into_bytes();
        for (name, value) in headers {
            out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(body);
        out
    }

    pub(crate) fn ok_with_length(body: &[u8]) -> Vec<u8> {
        response(
            "200 OK",
            &[("Content-Length", &body.len().to_string())],
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;
    use zc_rt::{FakeClock, SystemClock};

    fn parse(text: &str) -> NetResult<ResponseHead> {
        let mut conn = scripted_conn(vec![text.as_bytes().to_vec()]);
        read_response_head(&mut conn, &Limits::default())
    }

    #[test]
    fn parses_status_line_and_headers() {
        let head = parse("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-Multi:  a \r\nx-multi: b\r\n\r\nBODY").unwrap();
        assert_eq!(
            (head.minor, head.status, head.reason.as_str()),
            (1, 200, "OK")
        );
        assert_eq!(head.headers.get("content-type"), Some("text/event-stream"));
        assert_eq!(
            head.headers.get_all("X-Multi").collect::<Vec<_>>(),
            ["a", "b"]
        );
        let mut conn = scripted_conn(vec![b"HTTP/1.0 404\r\n\r\nrest".to_vec()]);
        let head = read_response_head(&mut conn, &Limits::default()).unwrap();
        assert_eq!(
            (head.minor, head.status, head.reason.as_str()),
            (0, 404, "")
        );
        assert_eq!(conn.buffered(), b"rest");
    }

    #[test]
    fn accepts_bare_line_feeds_and_leading_blank_lines() {
        let head = parse("\r\nHTTP/1.1 204 No Content\nServer: t\n\n").unwrap();
        assert_eq!(head.status, 204);
        assert_eq!(head.headers.get("server"), Some("t"));
    }

    #[test]
    fn interim_responses_are_skipped_but_101_is_returned() {
        let head = parse("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 102 Processing\r\n\r\nHTTP/1.1 201 Created\r\n\r\n").unwrap();
        assert_eq!(head.status, 201);
        let upgrade =
            parse("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n").unwrap();
        assert_eq!(upgrade.status, 101);
    }

    #[test]
    fn rejects_malformed_heads() {
        let bad = [
            "HTTP/2.0 200 OK\r\n\r\n",
            "HTTP/1.1 20 OK\r\n\r\n",
            "HTTP/1.1 2x0 OK\r\n\r\n",
            "HTTP/1.1 099 Low\r\n\r\n",
            "HTTP/1.1 200OK\r\n\r\n",
            "ICY 200 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\nNo colon here\r\n\r\n",
            "HTTP/1.1 200 OK\r\n folded: value\r\n\r\n",
            "HTTP/1.1 200 OK\r\nBad Name: v\r\n\r\n",
            "HTTP/1.1 200 OK\r\nX: a\0b\r\n\r\n",
            "HTTP/1.1 200 OK\r\n: empty\r\n\r\n",
        ];
        for head in bad {
            assert!(parse(head).is_err(), "{head:?} must be rejected");
        }
    }

    #[test]
    fn a_closed_connection_is_reported_before_and_inside_a_head() {
        let mut conn = scripted_conn(Vec::new());
        let err = read_response_head(&mut conn, &Limits::default()).unwrap_err();
        assert_eq!(err.code(), "UND_ERR_SOCKET");
        assert_eq!(conn.total_read(), 0);
        let mut conn = scripted_conn(vec![b"HTTP/1.1 200 OK\r\nX: y\r\n".to_vec()]);
        assert!(read_response_head(&mut conn, &Limits::default()).is_err());
        assert!(conn.total_read() > 0);
    }

    #[test]
    fn head_limits_are_enforced() {
        let limits = Limits {
            max_head_bytes: 256,
            max_headers: 3,
            ..Limits::default()
        };
        let huge = format!("HTTP/1.1 200 OK\r\nX-Big: {}\r\n\r\n", "a".repeat(1000));
        let mut conn = scripted_conn(pieces(huge.as_bytes(), 64));
        let err = read_response_head(&mut conn, &limits).unwrap_err();
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        let many = "HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\nC: 3\r\nD: 4\r\n\r\n";
        let mut conn = scripted_conn(vec![many.as_bytes().to_vec()]);
        assert!(matches!(
            read_response_head(&mut conn, &limits),
            Err(NetError::Protocol(_))
        ));
        let endless = "\r\n".repeat(20);
        let mut conn = scripted_conn(vec![endless.into_bytes()]);
        assert!(read_response_head(&mut conn, &Limits::default()).is_err());
        let mut interim = String::new();
        for _ in 0..40 {
            interim.push_str("HTTP/1.1 100 Continue\r\n\r\n");
        }
        let mut conn = scripted_conn(vec![interim.into_bytes()]);
        assert!(read_response_head(&mut conn, &Limits::default()).is_err());
    }

    #[test]
    fn a_large_head_below_the_limit_grows_the_buffer() {
        let big = format!("HTTP/1.1 200 OK\r\nX-Big: {}\r\n\r\n", "b".repeat(40_000));
        let mut conn = scripted_conn(pieces(big.as_bytes(), 1500));
        let head = read_response_head(&mut conn, &Limits::default()).unwrap();
        assert_eq!(head.headers.get("x-big").map(str::len), Some(40_000));
    }

    #[test]
    fn heads_split_at_every_byte_boundary_parse_the_same() {
        let text = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: keep-alive\r\n\r\nhello";
        for split in 0..text.len() {
            let mut conn = scripted_conn(vec![text[..split].to_vec(), text[split..].to_vec()]);
            let head = read_response_head(&mut conn, &Limits::default()).unwrap();
            assert_eq!(head.status, 200, "split at {split}");
            assert_eq!(head.headers.content_length().unwrap(), Some(5));
            let mut body = [0u8; 8];
            let mut got = Vec::new();
            loop {
                let count = conn.read(&mut body).unwrap();
                if count == 0 {
                    break;
                }
                got.extend_from_slice(&body[..count]);
            }
            assert_eq!(got, b"hello", "split at {split}");
        }
    }

    #[test]
    fn requests_are_encoded_with_host_first_and_a_true_content_length() {
        let mut headers = Headers::from_pairs([
            ("Accept", "text/event-stream"),
            ("Content-Length", "999"),
            ("host", "h:1"),
        ]);
        headers.append("X-Api-Key", "k");
        let wire = encode_request("POST", "/v1/messages?x=1", &headers, b"{\"a\":1}").unwrap();
        assert_eq!(
            String::from_utf8(wire).unwrap(),
            "POST /v1/messages?x=1 HTTP/1.1\r\nHost: h:1\r\nAccept: text/event-stream\r\nX-Api-Key: k\r\nContent-Length: 7\r\n\r\n{\"a\":1}"
        );
        let get = encode_request("GET", "/", &Headers::from_pairs([("Host", "h")]), b"").unwrap();
        assert_eq!(
            String::from_utf8(get).unwrap(),
            "GET / HTTP/1.1\r\nHost: h\r\n\r\n"
        );
        let empty_post =
            encode_request("POST", "/", &Headers::from_pairs([("Host", "h")]), b"").unwrap();
        assert!(
            String::from_utf8(empty_post)
                .unwrap()
                .contains("Content-Length: 0\r\n")
        );
    }

    #[test]
    fn request_encoding_refuses_injection_and_missing_host() {
        let host = Headers::from_pairs([("Host", "h")]);
        assert!(encode_request("GET /x", "/", &host, b"").is_err());
        assert!(encode_request("GET", "/a b", &host, b"").is_err());
        assert!(encode_request("GET", "", &host, b"").is_err());
        assert!(encode_request("GET", "/\r\nX: y", &host, b"").is_err());
        assert!(encode_request("GET", "/", &Headers::new(), b"").is_err());
        let injected = Headers::from_pairs([("Host", "h"), ("X-A", "v\r\nInjected: 1")]);
        assert!(encode_request("GET", "/", &injected, b"").is_err());
        let chunked = Headers::from_pairs([("Host", "h"), ("Transfer-Encoding", "chunked")]);
        assert!(matches!(
            encode_request("POST", "/", &chunked, b"x"),
            Err(NetError::Unsupported(_))
        ));
    }

    #[test]
    fn the_refusal_of_a_target_leaves_its_query_out() {
        let host = Headers::from_pairs([("Host", "h")]);
        let cases = [
            ("/a b?token=elderflower", "\"/a b?...\""),
            ("/a?token=elderflower x", "\"/a?...\""),
            ("/a b#elderflower", "\"/a b#...\""),
            ("/a b", "\"/a b\""),
            ("", "\"\""),
        ];
        for (target, shown) in cases {
            let refused = encode_request("GET", target, &host, b"");
            let text = refused.expect_err("the target is refused").to_string();
            assert!(!text.contains("elderflower"), "the text holds the query");
            assert!(text.ends_with(&format!("invalid request target: {shown}")));
        }
    }

    fn head_with(status: u16, minor: u8, fields: &[(&str, &str)]) -> ResponseHead {
        ResponseHead {
            minor,
            status,
            reason: String::new(),
            headers: Headers::from_pairs(fields.iter().copied()),
        }
    }

    #[test]
    fn framing_follows_rfc_9112() {
        let cases: Vec<(&str, ResponseHead, Framing)> = vec![
            (
                "GET",
                head_with(200, 1, &[("Content-Length", "5")]),
                Framing::Length(5),
            ),
            (
                "GET",
                head_with(200, 1, &[("Transfer-Encoding", "chunked")]),
                Framing::Chunked,
            ),
            (
                "GET",
                head_with(
                    200,
                    1,
                    &[
                        ("Transfer-Encoding", "gzip, chunked"),
                        ("Content-Length", "9"),
                    ],
                ),
                Framing::Chunked,
            ),
            (
                "GET",
                head_with(200, 1, &[("Transfer-Encoding", "gzip")]),
                Framing::UntilClose,
            ),
            ("GET", head_with(200, 1, &[]), Framing::UntilClose),
            (
                "HEAD",
                head_with(200, 1, &[("Content-Length", "5")]),
                Framing::NoBody,
            ),
            ("GET", head_with(204, 1, &[]), Framing::NoBody),
            (
                "GET",
                head_with(304, 1, &[("Content-Length", "5")]),
                Framing::NoBody,
            ),
            (
                "GET",
                head_with(200, 1, &[("Content-Length", "0")]),
                Framing::Length(0),
            ),
        ];
        for (method, head, want) in cases {
            assert_eq!(framing(method, &head).unwrap(), want, "{method} {head:?}");
        }
        assert!(framing("GET", &head_with(200, 1, &[("Content-Length", "x")])).is_err());
        assert!(
            framing(
                "GET",
                &head_with(200, 1, &[("Content-Length", "1"), ("Content-Length", "2")])
            )
            .is_err()
        );
    }

    #[test]
    fn keep_alive_rules() {
        assert!(keep_alive(&head_with(200, 1, &[])));
        assert!(!keep_alive(&head_with(200, 1, &[("Connection", "close")])));
        assert!(!keep_alive(&head_with(
            200,
            1,
            &[("Connection", "Keep-Alive, Close")]
        )));
        assert!(!keep_alive(&head_with(200, 0, &[])));
        assert!(keep_alive(&head_with(
            200,
            0,
            &[("Connection", "keep-alive")]
        )));
    }

    #[test]
    fn compressed_bodies_are_recognized() {
        assert_eq!(unsupported_coding(&head_with(200, 1, &[])), None);
        assert_eq!(
            unsupported_coding(&head_with(200, 1, &[("Content-Encoding", "identity")])),
            None
        );
        assert_eq!(
            unsupported_coding(&head_with(200, 1, &[("Content-Encoding", "gzip")])).as_deref(),
            Some("gzip")
        );
        assert_eq!(
            unsupported_coding(&head_with(200, 1, &[("Content-Encoding", "br, zstd")])).as_deref(),
            Some("br, zstd")
        );
        assert_eq!(
            unsupported_coding(&head_with(
                200,
                1,
                &[("Transfer-Encoding", "gzip, chunked")]
            ))
            .as_deref(),
            Some("gzip")
        );
        assert_eq!(
            unsupported_coding(&head_with(200, 1, &[("Transfer-Encoding", "chunked")])),
            None
        );
    }

    const CHUNKED: &[u8] =
        b"5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\nX-Trailer: a\r\nY:  b \r\n\r\nNEXT";

    fn decode_all(chunks: Vec<Vec<u8>>, out_size: usize) -> NetResult<(Vec<u8>, Headers, Vec<u8>)> {
        let mut conn = scripted_conn(chunks);
        let mut decoder = ChunkDecoder::new();
        let mut out = vec![0u8; out_size];
        let mut body = Vec::new();
        loop {
            let count = decoder.read(&mut conn, &mut out, &Limits::default())?;
            if count == 0 {
                break;
            }
            body.extend_from_slice(&out[..count]);
        }
        assert!(decoder.is_done());
        Ok((body, decoder.take_trailers(), conn.buffered().to_vec()))
    }

    #[test]
    fn chunked_bodies_decode_when_split_at_every_byte_boundary() {
        for split in 0..=CHUNKED.len() {
            let (body, trailers, rest) = decode_all(
                vec![CHUNKED[..split].to_vec(), CHUNKED[split..].to_vec()],
                64,
            )
            .unwrap();
            assert_eq!(body, b"hello world", "split at {split}");
            assert_eq!(trailers.get("x-trailer"), Some("a"), "split at {split}");
            assert_eq!(trailers.get("y"), Some("b"), "split at {split}");
            // Bytes after the final CRLF belong to the next message; the decoder only holds
            // those that arrived in the same read as the end of this body.
            assert!(
                b"NEXT".starts_with(&rest),
                "split at {split}: leftover {rest:?}"
            );
            if split < CHUNKED.len() - b"NEXT".len() {
                assert_eq!(rest, b"NEXT", "split at {split}");
            }
        }
    }

    #[test]
    fn chunked_bodies_decode_byte_by_byte_and_with_tiny_output_buffers() {
        let (body, trailers, rest) = decode_all(pieces(CHUNKED, 1), 64).unwrap();
        assert_eq!((body.as_slice(), trailers.len()), (&b"hello world"[..], 2));
        assert!(
            rest.is_empty(),
            "one byte per read leaves nothing buffered past the end: {rest:?}"
        );
        let (body, _, _) = decode_all(vec![CHUNKED.to_vec()], 1).unwrap();
        assert_eq!(body, b"hello world");
        let (body, _, _) = decode_all(pieces(CHUNKED, 3), 4).unwrap();
        assert_eq!(body, b"hello world");
    }

    #[test]
    fn chunked_edge_cases() {
        let (body, trailers, _) = decode_all(vec![b"0\r\n\r\n".to_vec()], 8).unwrap();
        assert!(body.is_empty() && trailers.is_empty());
        let (body, _, _) = decode_all(vec![b"A\r\n0123456789\r\n0\r\n\r\n".to_vec()], 8).unwrap();
        assert_eq!(body, b"0123456789");
        let (body, _, _) = decode_all(vec![b"1\nx\n0\n\n".to_vec()], 8).unwrap();
        assert_eq!(body, b"x");
        let (body, _, _) = decode_all(vec![b"1  \r\nx\r\n0\r\n\r\n".to_vec()], 8).unwrap();
        assert_eq!(body, b"x");
    }

    #[test]
    fn broken_chunked_bodies_are_errors() {
        let broken: [&[u8]; 8] = [
            b"zz\r\nabc\r\n",
            b"\r\nabc\r\n",
            b"3\r\nabcXX0\r\n\r\n",
            b"3\r\nab",
            b"3\r\nabc\r\n",
            b"10000000000000000\r\nx",
            b"0\r\nNo-Colon\r\n\r\n",
            b"0\r\nX: y\r\n",
        ];
        for bytes in broken {
            assert!(
                decode_all(vec![bytes.to_vec()], 8).is_err(),
                "{:?}",
                String::from_utf8_lossy(bytes)
            );
        }
        let long_line = format!("{}\r\n", "1".repeat(20_000));
        assert!(decode_all(pieces(long_line.as_bytes(), 1000), 8).is_err());
        let limits = Limits {
            max_trailer_bytes: 32,
            ..Limits::default()
        };
        let mut conn = scripted_conn(vec![
            format!("0\r\nX: {}\r\n\r\n", "t".repeat(100)).into_bytes(),
        ]);
        let mut out = [0u8; 8];
        assert!(
            ChunkDecoder::new()
                .read(&mut conn, &mut out, &limits)
                .is_err()
        );
    }

    #[test]
    fn conn_reads_buffered_bytes_first_and_writes_through() {
        let mut conn = scripted_conn(vec![b"abcdef".to_vec()]);
        assert_eq!(conn.fill().unwrap(), 6);
        conn.consume(2);
        assert_eq!(conn.buffered(), b"cdef");
        let mut out = [0u8; 3];
        assert_eq!(conn.read(&mut out).unwrap(), 3);
        assert_eq!(&out, b"cde");
        assert_eq!(conn.read(&mut out).unwrap(), 1);
        assert_eq!(conn.read(&mut out).unwrap(), 0);
        assert_eq!(conn.total_read(), 6);
        assert_eq!(conn.read(&mut []).unwrap(), 0);
        conn.write_all(b"ping").unwrap();
    }

    #[test]
    fn upgraded_connections_deliver_buffered_bytes_first() {
        let mut conn = scripted_conn(vec![
            b"HTTP/1.1 101 Switching Protocols\r\n\r\nEXTRA".to_vec(),
            b"more".to_vec(),
        ]);
        let head = read_response_head(&mut conn, &Limits::default()).unwrap();
        assert_eq!(head.status, 101);
        let mut upgraded = conn.into_upgraded();
        let mut got = Vec::new();
        let mut out = [0u8; 16];
        loop {
            let count = upgraded.read(&mut out).unwrap();
            if count == 0 {
                break;
            }
            got.extend_from_slice(&out[..count]);
        }
        assert_eq!(got, b"EXTRAmore");
        upgraded.write_all(b"x").unwrap();
    }

    #[test]
    fn looks_alive_distinguishes_idle_closed_and_noisy_peers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let conn = Conn::new(Box::new(client));
        assert!(conn.looks_alive());
        peer.write_all(b"x").unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while conn.looks_alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            !conn.looks_alive(),
            "unexpected bytes make a connection unusable"
        );
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (peer, _) = listener.accept().unwrap();
        let conn = Conn::new(Box::new(client));
        drop(peer);
        let deadline = Instant::now() + Duration::from_secs(2);
        while conn.looks_alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            !conn.looks_alive(),
            "a closed peer makes a connection unusable"
        );
    }

    #[test]
    fn ctl_cancellation_wakes_a_blocked_read_within_200_ms() {
        let server = TestServer::start(|mut peer| peer.hold_open());
        let socket = TcpStream::connect(server.addr).unwrap();
        let ctl = Ctl::new(Arc::new(SystemClock::new()), None);
        ctl.attach(&socket).unwrap();
        let mut conn = Conn::new(Box::new(socket));
        conn.set_ctl(Some(ctl.clone()));
        let token = CancelToken::new();
        let _link = ctl.link(&token);
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = conn.fill().unwrap_err();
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
        assert!(ctl.token().is_cancelled());
        assert!(matches!(conn.fill(), Err(NetError::Cancelled(_))));
    }

    #[test]
    fn ctl_idle_watchdog_follows_the_clock_and_rearms_lazily() {
        let clock = FakeClock::new(0);
        let ctl = Ctl::new(Arc::new(clock.clone()), Some(Duration::from_millis(100)));
        ctl.begin_wait(Phase::Body);
        clock.advance(Duration::from_millis(60));
        ctl.end_wait();
        ctl.begin_wait(Phase::Body);
        clock.advance(Duration::from_millis(60));
        assert!(
            ctl.check().is_ok(),
            "the wait restarted at 60 ms, so 120 ms in total is not idle"
        );
        clock.advance(Duration::from_millis(41));
        assert!(matches!(ctl.check(), Err(NetError::Timeout(Phase::Body))));
        assert!(ctl.token().is_cancelled());
    }

    #[test]
    fn ctl_idle_watchdog_ignores_time_spent_outside_waits() {
        let clock = FakeClock::new(0);
        let ctl = Ctl::new(Arc::new(clock.clone()), Some(Duration::from_millis(100)));
        ctl.begin_wait(Phase::Headers);
        ctl.end_wait();
        clock.advance(Duration::from_secs(10));
        assert!(ctl.check().is_ok());
        ctl.begin_wait(Phase::Headers);
        clock.advance(Duration::from_millis(100));
        assert!(matches!(
            ctl.check(),
            Err(NetError::Timeout(Phase::Headers))
        ));
    }

    #[test]
    fn ctl_deadlines_name_their_phase_and_can_be_dropped() {
        let clock = FakeClock::new(0);
        let ctl = Ctl::new(Arc::new(clock.clone()), None);
        ctl.set_phase(Phase::Tls);
        let kept = ctl.schedule_trip(Duration::from_millis(50), None);
        let dropped = ctl.schedule_trip(Duration::from_millis(10), Some(Phase::Total));
        drop(dropped);
        clock.advance(Duration::from_millis(30));
        assert!(ctl.check().is_ok());
        clock.advance(Duration::from_millis(30));
        assert!(matches!(ctl.check(), Err(NetError::Timeout(Phase::Tls))));
        drop(kept);
        ctl.trip(Trip::Cancelled(CancelReason::User));
        assert!(
            matches!(ctl.check(), Err(NetError::Timeout(Phase::Tls))),
            "the first stop wins"
        );
    }

    #[test]
    fn ctl_finish_detaches_the_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let ctl = Ctl::new(Arc::new(SystemClock::new()), None);
        ctl.attach(&socket).unwrap();
        ctl.finish();
        ctl.trip(Trip::Cancelled(CancelReason::Shutdown));
        peer.write_all(b"still open").unwrap();
        let mut buffer = [0u8; 16];
        let mut reader = &socket;
        assert_eq!(reader.read(&mut buffer).unwrap(), 10);
    }
}
