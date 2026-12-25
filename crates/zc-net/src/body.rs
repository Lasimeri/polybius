//! `Body`: the reader of a response body.
//!
//! The port has no TypeScript file for this: it replaces the `ReadableStream` body of a `fetch`
//! `Response` (and the `Readable.toWeb(message)` of `incoming-response.ts`). A body is a blocking
//! pull reader: [`Body::read`] fills a buffer and returns `Ok(0)` at the end.
//!
//! A live body owns its connection and the request's control block ([`crate::http1::Ctl`]). The
//! cancel token that was given to `Client::send` stays in force while the body is read, so
//! cancelling it (or a connect, idle or total timeout) wakes a blocked read within milliseconds
//! and the read returns `Cancelled` or `Timeout`. `read` also takes a token of its own for the
//! call; firing it stops the request the same way. When the body is read to its end and the
//! connection can be kept alive, the connection goes back to the client's pool; dropping a body
//! that is not finished closes the connection.
//!
//! Compressed bodies are not decoded (requests send `Accept-Encoding: identity`): the first read
//! of a body whose `Content-Encoding` is not `identity` fails with a clear `Unsupported` error,
//! and the status and headers of the response stay readable.

use std::fmt;
use std::io;
use std::sync::Arc;

use zc_rt::{CancelGuard, CancelToken, Scheduled};

use crate::error::{NetError, NetResult, Phase};
use crate::headers::Headers;
use crate::http1::{ChunkDecoder, Conn, Ctl, Framing, Limits};

const READ_CHUNK: usize = 16 * 1024;

/// Returns a connection to the pool of the client that opened it.
pub(crate) struct Release(pub(crate) Box<dyn FnOnce(Conn) + Send>);

/// What the client hands over to build a live body.
pub(crate) struct LiveParts {
    pub(crate) conn: Conn,
    pub(crate) framing: Framing,
    pub(crate) ctl: Arc<Ctl>,
    pub(crate) link: Option<CancelGuard>,
    pub(crate) timers: Vec<Scheduled>,
    pub(crate) keep_alive: bool,
    pub(crate) release: Option<Release>,
    pub(crate) rejected: Option<String>,
    pub(crate) limits: Limits,
}

enum LiveFraming {
    Length(u64),
    Chunked(ChunkDecoder),
    UntilClose,
}

struct Live {
    conn: Option<Conn>,
    framing: LiveFraming,
    ctl: Arc<Ctl>,
    link: Option<CancelGuard>,
    timers: Vec<Scheduled>,
    keep_alive: bool,
    release: Option<Release>,
    rejected: Option<String>,
    limits: Limits,
    content_length: Option<u64>,
    done: bool,
    trailers: Option<Headers>,
}

impl Live {
    fn abort(&mut self) {
        self.ctl.finish();
        self.link = None;
        self.timers.clear();
        self.conn = None;
        self.release = None;
        self.done = true;
    }

    fn complete(&mut self, reusable: bool) {
        if let LiveFraming::Chunked(decoder) = &mut self.framing {
            self.trailers = Some(decoder.take_trailers());
        }
        self.ctl.finish();
        self.link = None;
        self.timers.clear();
        self.done = true;
        if let Some(mut conn) = self.conn.take() {
            conn.set_ctl(None);
            if reusable
                && self.keep_alive
                && conn.buffered().is_empty()
                && let Some(release) = self.release.take()
            {
                (release.0)(conn);
            }
        }
    }

    fn read(&mut self, buf: &mut [u8], cancel: Option<&CancelToken>) -> NetResult<usize> {
        if buf.is_empty() || self.done {
            return Ok(0);
        }
        if let Some(coding) = &self.rejected {
            return Err(NetError::Unsupported(format!(
                "the response body is compressed (content-encoding: {coding}) and this client only accepts identity"
            )));
        }
        let _hook = cancel.map(|token| self.ctl.link(token));
        self.ctl.check()?;
        let Some(conn) = self.conn.as_mut() else {
            return Err(NetError::Protocol(
                "the response body was aborted".to_string(),
            ));
        };
        conn.set_phase(Phase::Body);
        // The arms only read; `finish` says whether the body ended and whether the connection
        // may be reused, and `complete` runs after the borrows of the arms are over.
        let (count, finish) = match &mut self.framing {
            LiveFraming::Length(remaining) => {
                if *remaining == 0 {
                    (0, Some(true))
                } else {
                    let want = usize::try_from(*remaining)
                        .unwrap_or(usize::MAX)
                        .min(buf.len());
                    let count = conn.read(&mut buf[..want])?;
                    if count == 0 {
                        return Err(NetError::Io(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            format!(
                                "the response body ended {remaining} bytes before its Content-Length"
                            ),
                        )));
                    }
                    *remaining -= count as u64;
                    (count, (*remaining == 0).then_some(true))
                }
            }
            LiveFraming::Chunked(decoder) => {
                let count = decoder.read(conn, buf, &self.limits)?;
                (count, (count == 0).then_some(true))
            }
            LiveFraming::UntilClose => {
                self.keep_alive = false;
                match conn.read(buf) {
                    Ok(0) => (0, Some(false)),
                    Ok(count) => (count, None),
                    // A TLS peer that closes without close_notify ends a close-delimited body.
                    Err(NetError::Io(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
                        (0, Some(false))
                    }
                    Err(err) => return Err(err),
                }
            }
        };
        if let Some(reusable) = finish {
            self.complete(reusable);
        }
        Ok(count)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if !self.done {
            self.abort();
        }
    }
}

enum Repr {
    Empty,
    Memory { data: Vec<u8>, pos: usize },
    Live(Box<Live>),
}

/// What runs when nothing more of a body will come: once, in the order in which it was added, and
/// at the latest when the body is dropped. It alone has a `Drop`, so a [`Body`] stays movable.
#[derive(Default)]
struct BodyEnd(Vec<Box<dyn FnOnce() + Send>>);

impl BodyEnd {
    fn run(&mut self) {
        for done in std::mem::take(&mut self.0) {
            done();
        }
    }
}

impl Drop for BodyEnd {
    fn drop(&mut self) {
        self.run();
    }
}

/// The reader of a response body.
pub struct Body {
    repr: Repr,
    // Behind `repr`: the connection of a dropped body is closed before `end` runs.
    end: BodyEnd,
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match &self.repr {
            Repr::Empty => "empty",
            Repr::Memory { .. } => "memory",
            Repr::Live(live) if live.done => "finished",
            Repr::Live(_) => "streaming",
        };
        f.debug_struct("Body").field("kind", &kind).finish()
    }
}

impl Body {
    fn new(repr: Repr) -> Body {
        Body {
            repr,
            end: BodyEnd::default(),
        }
    }

    /// A body without content.
    pub fn empty() -> Body {
        Body::new(Repr::Empty)
    }

    /// A body that is already in memory.
    pub fn from_bytes(data: Vec<u8>) -> Body {
        if data.is_empty() {
            return Body::empty();
        }
        Body::new(Repr::Memory { data, pos: 0 })
    }

    pub(crate) fn live(parts: LiveParts) -> Body {
        let (framing, content_length) = match parts.framing {
            Framing::Length(length) => (LiveFraming::Length(length), Some(length)),
            Framing::Chunked => (LiveFraming::Chunked(ChunkDecoder::new()), None),
            Framing::UntilClose | Framing::NoBody => (LiveFraming::UntilClose, None),
        };
        Body::new(Repr::Live(Box::new(Live {
            conn: Some(parts.conn),
            framing,
            ctl: parts.ctl,
            link: parts.link,
            timers: parts.timers,
            keep_alive: parts.keep_alive,
            release: parts.release,
            rejected: parts.rejected,
            limits: parts.limits,
            content_length,
            done: false,
            trailers: None,
        })))
    }

    /// Adds `done` to what runs at the end of this body (`FetchResponse::on_body_end`). Only a
    /// live body that is not finished has bytes to come: for every other one `done` runs now.
    pub(crate) fn on_end(mut self, done: impl FnOnce() + Send + 'static) -> Body {
        self.end.0.push(Box::new(done));
        if !matches!(&self.repr, Repr::Live(live) if !live.done) {
            self.end.run();
        }
        self
    }

    /// The length announced by `Content-Length`, when the body has one.
    pub fn content_length(&self) -> Option<u64> {
        match &self.repr {
            Repr::Empty => Some(0),
            Repr::Memory { data, .. } => Some(data.len() as u64),
            Repr::Live(live) => live.content_length,
        }
    }

    /// True once the end of the body was read (or the body was aborted).
    pub fn is_finished(&self) -> bool {
        match &self.repr {
            Repr::Empty => true,
            Repr::Memory { data, pos } => *pos >= data.len(),
            Repr::Live(live) => live.done,
        }
    }

    /// The trailer fields of a chunked body; `None` until the body is finished (and for bodies
    /// that are not chunked).
    pub fn trailers(&self) -> Option<&Headers> {
        match &self.repr {
            Repr::Live(live) => live.trailers.as_ref(),
            _ => None,
        }
    }

    /// Reads up to `buf.len()` bytes; `Ok(0)` is the end of the body. `cancel` is the token of
    /// this call (the token of the request stays in force as well). An error ends the body: the
    /// connection is closed and later reads fail or return `Ok(0)`.
    pub fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> NetResult<usize> {
        self.read_with(buf, Some(cancel))
    }

    fn read_with(&mut self, buf: &mut [u8], cancel: Option<&CancelToken>) -> NetResult<usize> {
        match &mut self.repr {
            Repr::Empty => Ok(0),
            Repr::Memory { data, pos } => {
                if let Some(token) = cancel {
                    token.check()?;
                }
                let count = buf.len().min(data.len() - *pos);
                buf[..count].copy_from_slice(&data[*pos..*pos + count]);
                *pos += count;
                Ok(count)
            }
            Repr::Live(live) => {
                let result = live.read(buf, cancel);
                if result.is_err() {
                    live.abort();
                }
                if live.done {
                    self.end.run();
                }
                result
            }
        }
    }

    /// Reads the whole body, failing with `TooLarge` when it is longer than `limit` bytes. The
    /// token of the request governs the wait.
    pub fn read_to_end(&mut self, limit: usize) -> NetResult<Vec<u8>> {
        self.read_all(limit, None)
    }

    /// Like [`Body::read_to_end`], with a token for this call as well.
    pub fn read_to_end_with(&mut self, limit: usize, cancel: &CancelToken) -> NetResult<Vec<u8>> {
        self.read_all(limit, Some(cancel))
    }

    fn read_all(&mut self, limit: usize, cancel: Option<&CancelToken>) -> NetResult<Vec<u8>> {
        if let Some(length) = self.content_length()
            && length > limit as u64
        {
            self.abort();
            return Err(NetError::TooLarge { limit });
        }
        let hint = self
            .content_length()
            .map_or(0, |length| length as usize)
            .min(limit)
            .min(1 << 20);
        let mut out = Vec::with_capacity(hint);
        let mut chunk = vec![0u8; READ_CHUNK.min(limit.saturating_add(1)).max(1)];
        loop {
            let count = self.read_with(&mut chunk, cancel)?;
            if count == 0 {
                return Ok(out);
            }
            if out.len() + count > limit {
                self.abort();
                return Err(NetError::TooLarge { limit });
            }
            out.extend_from_slice(&chunk[..count]);
        }
    }

    /// Gives up on the body: the connection is closed.
    pub fn abort(&mut self) {
        if let Repr::Live(live) = &mut self.repr
            && !live.done
        {
            live.abort();
            self.end.run();
        }
    }

    /// An `io::Read` view of the body for code that wants one; every read uses `cancel`.
    pub fn reader<'a>(&'a mut self, cancel: &'a CancelToken) -> BodyReader<'a> {
        BodyReader { body: self, cancel }
    }
}

/// The `io::Read` view of a [`Body`] (see [`Body::reader`]); a [`NetError`] becomes an
/// `io::Error` of kind `Other` that carries it.
pub struct BodyReader<'a> {
    body: &'a mut Body,
    cancel: &'a CancelToken,
}

impl io::Read for BodyReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf, self.cancel).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http1::testutil::*;
    use std::io::Read;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use zc_rt::{CancelReason, FakeClock, SystemClock};

    type Pooled = Arc<Mutex<Option<Conn>>>;

    fn live_body(conn: Conn, framing: Framing, keep_alive: bool) -> (Body, Arc<Ctl>, Pooled) {
        live_body_with(conn, framing, keep_alive, None, None)
    }

    fn live_body_with(
        mut conn: Conn,
        framing: Framing,
        keep_alive: bool,
        rejected: Option<String>,
        idle: Option<Duration>,
    ) -> (Body, Arc<Ctl>, Pooled) {
        let ctl = Ctl::new(Arc::new(SystemClock::new()), idle);
        ctl.attach(conn.socket()).unwrap();
        conn.set_ctl(Some(ctl.clone()));
        let pooled: Pooled = Arc::new(Mutex::new(None));
        let target = pooled.clone();
        let release = Release(Box::new(move |conn| {
            *target.lock().unwrap() = Some(conn);
        }));
        let body = Body::live(LiveParts {
            conn,
            framing,
            ctl: ctl.clone(),
            link: None,
            timers: Vec::new(),
            keep_alive,
            release: Some(release),
            rejected,
            limits: Limits::default(),
        });
        (body, ctl, pooled)
    }

    fn drain(body: &mut Body, buf_size: usize) -> NetResult<Vec<u8>> {
        let token = CancelToken::new();
        let mut buf = vec![0u8; buf_size];
        let mut out = Vec::new();
        loop {
            let count = body.read(&mut buf, &token)?;
            if count == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&buf[..count]);
        }
    }

    #[test]
    fn memory_and_empty_bodies() {
        let mut empty = Body::empty();
        assert!(empty.is_finished());
        assert_eq!(empty.content_length(), Some(0));
        assert_eq!(drain(&mut empty, 4).unwrap(), b"");
        let mut memory = Body::from_bytes(b"hello".to_vec());
        assert!(!memory.is_finished());
        assert_eq!(memory.content_length(), Some(5));
        assert_eq!(drain(&mut memory, 2).unwrap(), b"hello");
        assert!(memory.is_finished());
        assert!(Body::from_bytes(Vec::new()).is_finished());
        let mut again = Body::from_bytes(b"x".to_vec());
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        assert!(
            again
                .read(&mut [0u8; 4], &token)
                .unwrap_err()
                .is_cancelled()
        );
        assert_eq!(format!("{:?}", Body::empty()), "Body { kind: \"empty\" }");
    }

    #[test]
    fn a_fixed_length_body_returns_the_connection_to_the_pool() {
        let conn = scripted_conn(pieces(b"0123456789", 3));
        let (mut body, ctl, pooled) = live_body(conn, Framing::Length(10), true);
        assert_eq!(body.content_length(), Some(10));
        assert_eq!(drain(&mut body, 4).unwrap(), b"0123456789");
        assert!(body.is_finished());
        assert!(
            pooled.lock().unwrap().is_some(),
            "the connection must be released at the end"
        );
        assert!(ctl.check().is_ok());
        assert!(body.trailers().is_none());
        let token = CancelToken::new();
        assert_eq!(body.read(&mut [0u8; 4], &token).unwrap(), 0);
    }

    #[test]
    fn a_connection_that_must_close_is_not_released() {
        let conn = scripted_conn(vec![b"abc".to_vec()]);
        let (mut body, _ctl, pooled) = live_body(conn, Framing::Length(3), false);
        assert_eq!(drain(&mut body, 8).unwrap(), b"abc");
        assert!(pooled.lock().unwrap().is_none());
        let conn = scripted_conn(vec![b"abcEXTRA".to_vec()]);
        let (mut body, _ctl, pooled) = live_body(conn, Framing::Length(3), true);
        assert_eq!(drain(&mut body, 3).unwrap(), b"abc");
        assert!(
            pooled.lock().unwrap().is_none(),
            "unexpected bytes after the body make it unusable"
        );
    }

    #[test]
    fn a_truncated_fixed_length_body_is_an_error_and_closes() {
        let conn = scripted_conn(vec![b"abc".to_vec()]);
        let (mut body, _ctl, pooled) = live_body(conn, Framing::Length(10), true);
        let err = drain(&mut body, 8).unwrap_err();
        assert_eq!(err.code(), "UND_ERR_SOCKET");
        assert!(pooled.lock().unwrap().is_none());
        assert!(body.is_finished());
    }

    #[test]
    fn a_chunked_body_keeps_its_trailers() {
        let wire = b"3\r\nabc\r\n2\r\nde\r\n0\r\nX-Sum: 5\r\n\r\n";
        let conn = scripted_conn(pieces(wire, 2));
        let (mut body, _ctl, pooled) = live_body(conn, Framing::Chunked, true);
        assert_eq!(body.content_length(), None);
        assert_eq!(drain(&mut body, 16).unwrap(), b"abcde");
        assert_eq!(
            body.trailers().and_then(|trailers| trailers.get("x-sum")),
            Some("5")
        );
        assert!(pooled.lock().unwrap().is_some());
    }

    #[test]
    fn a_close_delimited_body_ends_at_eof_and_is_never_reused() {
        let conn = scripted_conn(vec![b"par".to_vec(), b"ts".to_vec()]);
        let (mut body, _ctl, pooled) = live_body(conn, Framing::UntilClose, true);
        assert_eq!(drain(&mut body, 16).unwrap(), b"parts");
        assert!(pooled.lock().unwrap().is_none());
    }

    #[test]
    fn broken_chunking_aborts_the_body() {
        let conn = scripted_conn(vec![b"zz\r\n".to_vec()]);
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::Chunked, true);
        assert!(matches!(drain(&mut body, 8), Err(NetError::Protocol(_))));
        assert!(body.is_finished());
    }

    #[test]
    fn read_to_end_enforces_the_limit() {
        let conn = scripted_conn(vec![b"0123456789".to_vec()]);
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::Length(10), true);
        assert!(matches!(
            body.read_to_end(9),
            Err(NetError::TooLarge { limit: 9 })
        ));
        let conn = scripted_conn(vec![b"0123456789".to_vec()]);
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::Length(10), true);
        assert_eq!(body.read_to_end(10).unwrap(), b"0123456789");
        let conn = scripted_conn(pieces(b"0123456789", 4));
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::UntilClose, false);
        assert!(matches!(
            body.read_to_end(6),
            Err(NetError::TooLarge { limit: 6 })
        ));
        let mut memory = Body::from_bytes(vec![1; 100]);
        assert!(matches!(
            memory.read_to_end(99),
            Err(NetError::TooLarge { .. })
        ));
        let mut memory = Body::from_bytes(vec![1; 100]);
        assert_eq!(memory.read_to_end(100).unwrap().len(), 100);
    }

    #[test]
    fn a_compressed_body_is_rejected_with_a_clear_error() {
        let conn = scripted_conn(vec![b"\x1f\x8b gzip bytes".to_vec()]);
        let (mut body, _ctl, pooled) = live_body_with(
            conn,
            Framing::Length(14),
            true,
            Some("gzip".to_string()),
            None,
        );
        let err = drain(&mut body, 8).unwrap_err();
        match &err {
            NetError::Unsupported(text) => {
                assert!(
                    text.contains("content-encoding: gzip") && text.contains("identity"),
                    "{text}"
                );
            }
            other => panic!("unexpected error: {other}"),
        }
        assert!(pooled.lock().unwrap().is_none());
        assert_eq!(err.code(), "ERR_UNSUPPORTED");
    }

    #[test]
    fn the_reader_view_works_with_io_read() {
        let conn = scripted_conn(pieces(b"streamed text", 5));
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::Length(13), true);
        let token = CancelToken::new();
        let mut text = String::new();
        body.reader(&token).read_to_string(&mut text).unwrap();
        assert_eq!(text, "streamed text");
        let mut failing = Body::from_bytes(b"x".to_vec());
        let cancelled = CancelToken::new();
        cancelled.cancel(CancelReason::Shutdown);
        let err = failing.reader(&cancelled).read(&mut [0u8; 2]).unwrap_err();
        let inner = err
            .get_ref()
            .and_then(|source| source.downcast_ref::<NetError>());
        assert!(matches!(
            inner,
            Some(NetError::Cancelled(CancelReason::Shutdown))
        ));
    }

    #[test]
    fn cancelling_a_blocked_body_read_returns_within_200_ms() {
        let server = TestServer::start(|mut peer| {
            peer.send(b"partial");
            peer.hold_open();
        });
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let conn = Conn::new(Box::new(socket));
        let (mut body, _ctl, _pooled) = live_body(conn, Framing::Length(1000), true);
        let token = CancelToken::new();
        let mut buf = [0u8; 64];
        let first = body.read(&mut buf, &token).unwrap();
        assert_eq!(&buf[..first], b"partial");
        let remote = token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = body.read(&mut buf, &token).unwrap_err();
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
        assert!(body.is_finished());
    }

    #[test]
    fn the_request_token_cancels_a_body_read_that_has_no_token_of_its_own() {
        let server = TestServer::start(|mut peer| peer.hold_open());
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let conn = Conn::new(Box::new(socket));
        let (mut body, ctl, _pooled) = live_body(conn, Framing::Length(10), true);
        let request_token = CancelToken::new();
        let _link = ctl.link(&request_token);
        let remote = request_token.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            remote.cancel(CancelReason::Superseded);
        });
        let started = Instant::now();
        let err = body.read_to_end(100).unwrap_err();
        canceller.join().unwrap();
        assert!(
            matches!(err, NetError::Cancelled(CancelReason::Superseded)),
            "{err}"
        );
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn a_stalled_stream_times_out_as_a_body_timeout() {
        let server = TestServer::start(|mut peer| {
            peer.send(b"first");
            peer.hold_open();
        });
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let conn = Conn::new(Box::new(socket));
        let (mut body, _ctl, _pooled) = live_body_with(
            conn,
            Framing::UntilClose,
            false,
            None,
            Some(Duration::from_millis(60)),
        );
        let token = CancelToken::new();
        let mut buf = [0u8; 16];
        assert_eq!(body.read(&mut buf, &token).unwrap(), 5);
        let started = Instant::now();
        let err = body.read(&mut buf, &token).unwrap_err();
        let waited = started.elapsed();
        assert!(matches!(err, NetError::Timeout(Phase::Body)), "{err}");
        assert!(
            waited >= Duration::from_millis(40) && waited < Duration::from_millis(200),
            "{waited:?}"
        );
    }

    #[test]
    fn the_total_timer_ends_a_slow_body_and_is_dropped_with_it() {
        let clock = FakeClock::new(0);
        let server = TestServer::start(|mut peer| peer.hold_open());
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let ctl = Ctl::new(Arc::new(clock.clone()), None);
        let mut conn = Conn::new(Box::new(socket));
        ctl.attach(conn.socket()).unwrap();
        conn.set_ctl(Some(ctl.clone()));
        let timer = ctl.schedule_trip(Duration::from_secs(30), Some(Phase::Total));
        let mut body = Body::live(LiveParts {
            conn,
            framing: Framing::UntilClose,
            ctl: ctl.clone(),
            link: None,
            timers: vec![timer],
            keep_alive: false,
            release: None,
            rejected: None,
            limits: Limits::default(),
        });
        let advancer = clock.clone();
        let driver = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            advancer.advance(Duration::from_secs(31));
        });
        let err = body.read_to_end(1024).unwrap_err();
        driver.join().unwrap();
        assert!(matches!(err, NetError::Timeout(Phase::Total)), "{err}");
        assert_eq!(clock.pending_tasks(), 0);
    }

    #[test]
    fn a_released_connection_is_no_longer_controlled_by_the_request() {
        let server = TestServer::start(|mut peer| {
            peer.send(b"done");
            peer.hold_open();
        });
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let conn = Conn::new(Box::new(socket));
        let (mut body, ctl, pooled) = live_body(conn, Framing::Length(4), true);
        let request_token = CancelToken::new();
        let guard = ctl.link(&request_token);
        assert_eq!(drain(&mut body, 8).unwrap(), b"done");
        drop(guard);
        request_token.cancel(CancelReason::User);
        let conn = pooled
            .lock()
            .unwrap()
            .take()
            .expect("the connection was released");
        assert!(
            conn.looks_alive(),
            "cancelling after the body must not hurt the pooled connection"
        );
    }

    #[test]
    fn dropping_an_unfinished_body_closes_the_connection() {
        let (closed_tx, closed_rx) = std::sync::mpsc::channel();
        let server = TestServer::start(move |mut peer| {
            peer.hold_open();
            let _ = closed_tx.send(());
        });
        let socket = std::net::TcpStream::connect(server.addr).unwrap();
        let conn = Conn::new(Box::new(socket));
        let (body, _ctl, pooled) = live_body(conn, Framing::Length(10), true);
        drop(body);
        assert!(
            closed_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
            "the server must see the close"
        );
        assert!(pooled.lock().unwrap().is_none());
    }
}
