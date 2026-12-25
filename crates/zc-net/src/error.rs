//! The error type of `zc-net`.
//!
//! The port has no TypeScript file for this: it replaces the failures that Node's `fetch` and
//! undici raise (`TypeError: fetch failed` with a `cause.code`, `AbortError`, `TimeoutError`,
//! TLS verification errors). [`NetError::code`] gives the Node-style code (`ECONNRESET`,
//! `ENOTFOUND`, `CERT_HAS_EXPIRED`, ...) that the failure classifiers of the TypeScript code
//! match on, so the callers keep the same decisions without parsing messages.
//!
//! `Cancelled` is never logged or shown as a failure (docs/PORTING.md section 6).

use std::fmt;
use std::io::{self, IoSlice, Read, Write};
use std::net::TcpStream;

use zc_rt::{CancelReason, CancelToken, RtError};

use crate::http1::Io;

/// The stage of a request that a [`NetError::Timeout`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Name resolution.
    Dns,
    /// TCP connection set-up (all addresses of the host).
    Connect,
    /// TLS handshake.
    Tls,
    /// Writing the request head and body.
    Request,
    /// Waiting for the response status line and headers.
    Headers,
    /// Waiting for the next piece of a response body (the stream idle timeout).
    Body,
    /// The whole request, body included (the total timeout).
    Total,
}

impl Phase {
    /// A short lowercase name, used in messages.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Dns => "dns lookup",
            Phase::Connect => "connect",
            Phase::Tls => "tls handshake",
            Phase::Request => "request write",
            Phase::Headers => "response headers",
            Phase::Body => "response body",
            Phase::Total => "request",
        }
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Everything that can go wrong between a URL and a response body.
#[derive(Debug)]
pub enum NetError {
    /// The cancel token fired. Never reported as a failure.
    Cancelled(CancelReason),
    /// A timeout of the given phase expired.
    Timeout(Phase),
    /// The URL could not be parsed or cannot be requested (the text says why).
    InvalidUrl(String),
    /// Name resolution failed.
    Dns {
        /// The host that was looked up.
        host: String,
        /// The resolver's message.
        message: String,
    },
    /// No address of the host accepted a connection.
    Connect {
        /// `host:port` that was dialled.
        target: String,
        /// The error of the last attempt.
        source: io::Error,
    },
    /// The TLS handshake or a TLS record failed.
    Tls {
        /// A Node-style code such as `CERT_HAS_EXPIRED` (contains `CERT` or `TLS`, or is `UNABLE_TO_VERIFY_LEAF_SIGNATURE`: the codes `isTlsFailure` accepts).
        code: &'static str,
        /// The underlying message.
        message: String,
    },
    /// The peer sent something that is not valid HTTP/1.1, or a limit was exceeded.
    Protocol(String),
    /// An HTTP status that the caller turned into an error (`Response::error_for_status`).
    Status {
        /// The status code.
        status: u16,
        /// The reason phrase as sent by the server.
        status_text: String,
    },
    /// A feature this client does not implement (compressed bodies, unknown schemes).
    Unsupported(String),
    /// A body is larger than the limit the caller gave.
    TooLarge {
        /// The limit in bytes.
        limit: usize,
    },
    /// More redirects than allowed.
    TooManyRedirects {
        /// The limit that was exceeded.
        limit: u8,
    },
    /// Any other socket error.
    Io(io::Error),
}

/// Result alias of the crate.
pub type NetResult<T> = Result<T, NetError>;

impl NetError {
    /// True for the `Cancelled` case.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, NetError::Cancelled(_))
    }

    /// True for any timeout.
    pub fn is_timeout(&self) -> bool {
        matches!(self, NetError::Timeout(_))
    }

    /// True for a TLS failure (certificate or handshake).
    pub fn is_tls(&self) -> bool {
        matches!(self, NetError::Tls { .. })
    }

    /// The Node-style error code that the TypeScript failure classifiers look for.
    pub fn code(&self) -> &'static str {
        match self {
            NetError::Cancelled(_) => "ABORT_ERR",
            NetError::Timeout(_) => "ETIMEDOUT",
            NetError::InvalidUrl(_) => "ERR_INVALID_URL",
            NetError::Dns { .. } => "ENOTFOUND",
            NetError::Connect { source, .. } => match io_code(source) {
                "UND_ERR_SOCKET" => "ECONNREFUSED",
                code => code,
            },
            NetError::Tls { code, .. } => code,
            NetError::Protocol(_) => "ERR_HTTP_PROTOCOL",
            NetError::Status { .. } => "ERR_HTTP_STATUS",
            NetError::Unsupported(_) => "ERR_UNSUPPORTED",
            NetError::TooLarge { .. } => "ERR_BODY_TOO_LARGE",
            NetError::TooManyRedirects { .. } => "ERR_TOO_MANY_REDIRECTS",
            NetError::Io(err) => io_code(err),
        }
    }

    /// Turns an I/O error that ended a blocking call into the right error: when `cancel` has
    /// fired the call was interrupted on purpose, so the result is `Cancelled`, never a network
    /// failure (the rule of docs/FOUNDATIONS.md section f08).
    pub fn from_io_checked(err: io::Error, cancel: &CancelToken) -> NetError {
        match cancel.reason() {
            Some(reason) => NetError::Cancelled(reason),
            None => NetError::Io(err),
        }
    }
}

/// The Node-style code of an I/O error: the errno name when the operating system gave one,
/// otherwise a code derived from the error kind. An error that carries its place
/// ([`NetError::met`]) answers with the code of the bare one.
pub fn io_code(err: &io::Error) -> &'static str {
    let own = err.get_ref().and_then(|own| own.downcast_ref::<Ended>());
    let err = own.map_or(err, |ended| &ended.source);
    if let Some(errno) = err.raw_os_error() {
        match errno {
            libc::ECONNREFUSED => return "ECONNREFUSED",
            libc::ECONNRESET => return "ECONNRESET",
            libc::ECONNABORTED => return "ECONNABORTED",
            libc::EPIPE => return "EPIPE",
            libc::ETIMEDOUT => return "ETIMEDOUT",
            libc::EHOSTUNREACH => return "EHOSTUNREACH",
            libc::ENETUNREACH => return "ENETUNREACH",
            libc::EADDRNOTAVAIL => return "EADDRNOTAVAIL",
            libc::EADDRINUSE => return "EADDRINUSE",
            libc::EMFILE => return "EMFILE",
            libc::ENOTCONN => return "ENOTCONN",
            _ => {}
        }
    }
    match err.kind() {
        io::ErrorKind::ConnectionRefused => "ECONNREFUSED",
        io::ErrorKind::ConnectionReset => "ECONNRESET",
        io::ErrorKind::ConnectionAborted => "ECONNABORTED",
        io::ErrorKind::BrokenPipe => "EPIPE",
        io::ErrorKind::TimedOut => "ETIMEDOUT",
        io::ErrorKind::NotConnected => "ENOTCONN",
        _ => "UND_ERR_SOCKET",
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Cancelled(reason) => write!(f, "The operation was aborted: {reason}"),
            NetError::Timeout(phase) => write!(f, "The {phase} timed out"),
            NetError::InvalidUrl(text) => write!(f, "Invalid URL: {text}"),
            NetError::Dns { host, message } => {
                write!(f, "getaddrinfo ENOTFOUND {host}: {message}")
            }
            NetError::Connect { target, source } => {
                write!(f, "connect {} {target}: {source}", io_code(source))
            }
            NetError::Tls { code, message } => write!(f, "TLS error {code}: {message}"),
            NetError::Protocol(text) => write!(f, "HTTP protocol error: {text}"),
            NetError::Status {
                status,
                status_text,
            } => {
                if status_text.is_empty() {
                    write!(f, "HTTP status {status}")
                } else {
                    write!(f, "HTTP status {status} {status_text}")
                }
            }
            NetError::Unsupported(text) => write!(f, "Unsupported: {text}"),
            NetError::TooLarge { limit } => {
                write!(f, "Response body exceeds the limit of {limit} bytes")
            }
            NetError::TooManyRedirects { limit } => {
                write!(f, "Too many redirects (limit {limit})")
            }
            NetError::Io(err) => write!(f, "{} {err}", io_code(err)),
        }
    }
}

impl std::error::Error for NetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NetError::Connect { source, .. } => Some(source),
            NetError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for NetError {
    fn from(err: io::Error) -> Self {
        NetError::Io(err)
    }
}

impl From<RtError> for NetError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => NetError::Cancelled(reason),
            RtError::Closed => NetError::Protocol("internal channel closed".to_string()),
            RtError::Io(err) => NetError::Io(err),
            RtError::Other(text) => NetError::Protocol(text),
        }
    }
}

impl NetError {
    /// Where an ended connection was met, and the `host:port` of the peer that was dialed (the
    /// proxy's where a proxy is dialed; never a user name, a path or a query). `None` for every
    /// other error, and for an end that carries a text of its own.
    ///
    /// * [`Phase::Request`]: the first write failed, nothing had been read or written before.
    /// * [`Phase::Connect`]: inside the handshake of the proxy's tunnel.
    /// * [`Phase::Tls`]: inside a TLS handshake.
    /// * [`Phase::Headers`]: any other read that failed.
    ///
    /// The place is carried inside the `io::Error`: its kind, [`NetError::code`] and the display
    /// text are those of the bare error, but its `raw_os_error()` is `None` and its derived debug
    /// text shows the place.
    pub fn met(&self) -> Option<(Phase, &str)> {
        let NetError::Io(err) = self else {
            return None;
        };
        let ended = err.get_ref()?.downcast_ref::<Ended>()?;
        Some((ended.phase, &ended.peer))
    }

    /// Marks an ended connection with the place it was met. The mark of a handshake replaces that
    /// of a read; the mark of the first write stays. An error with a payload of its own (a TLS
    /// error among them) is handed on untouched, with one exception: the end inside the tunnel's
    /// handshake ([`Phase::Connect`]) carries a text of `crate::proxy`, and is marked. A proxy
    /// spoken to over TLS that ends there without a `close_notify` gets the same mark: no row of
    /// the original holds that case.
    pub(crate) fn met_at(self, phase: Phase, peer: &str) -> NetError {
        match self {
            NetError::Io(err) => NetError::Io(marked(err, phase, peer)),
            other => other,
        }
    }
}

/// The payload of a marked `io::Error`. It has no `source()`, as the bare error has none.
#[derive(Debug)]
struct Ended {
    phase: Phase,
    peer: String,
    source: io::Error,
}

impl fmt::Display for Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.source.fmt(f)
    }
}

impl std::error::Error for Ended {}

fn marked(err: io::Error, phase: Phase, peer: &str) -> io::Error {
    let kind = err.kind();
    if !matches!(
        kind,
        io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
    ) {
        return err;
    }
    match err.downcast::<Ended>() {
        Ok(ended) if ended.phase == Phase::Headers => {
            io::Error::new(kind, Ended { phase, ..ended })
        }
        Ok(ended) => io::Error::new(kind, ended),
        Err(source) => {
            let tunnel = phase == Phase::Connect && kind == io::ErrorKind::UnexpectedEof;
            if source.get_ref().is_some() && !tunnel {
                return source;
            }
            let peer = peer.to_string();
            io::Error::new(
                kind,
                Ended {
                    phase,
                    peer,
                    source,
                },
            )
        }
    }
}

/// The stream to a dialed peer: marks the ends of the connection that its reads and its first
/// write meet. A later write that fails stays bare.
pub(crate) struct PeerStream<S: Io> {
    stream: S,
    peer: String,
    used: bool,
}

impl<S: Io> PeerStream<S> {
    /// `peer` is the `host:port` that was dialed.
    pub fn new(stream: S, peer: String) -> PeerStream<S> {
        PeerStream {
            stream,
            peer,
            used: false,
        }
    }

    fn written(&mut self, result: io::Result<usize>) -> io::Result<usize> {
        let first = !self.used;
        self.used = true;
        result.map_err(|err| match first {
            true => marked(err, Phase::Request, &self.peer),
            false => err,
        })
    }
}

impl<S: Io> Read for PeerStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.used = true;
        self.stream
            .read(buf)
            .map_err(|err| marked(err, Phase::Headers, &self.peer))
    }
}

impl<S: Io> Write for PeerStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let result = self.stream.write(buf);
        self.written(result)
    }

    /// Handed on, because the TLS session writes its records this way.
    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        let result = self.stream.write_vectored(bufs);
        self.written(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

impl<S: Io> Io for PeerStream<S> {
    fn socket(&self) -> &TcpStream {
        self.stream.socket()
    }
}

/// The marks themselves, without a client.
#[cfg(test)]
mod mark_tests {
    use super::*;
    use std::error::Error;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    const PEER: &str = "127.0.0.1:9";

    #[test]
    fn a_marked_error_answers_as_the_bare_one() {
        let makers: [fn() -> io::Error; 7] = [
            || io::Error::from_raw_os_error(libc::ECONNRESET),
            || io::Error::from_raw_os_error(libc::ECONNABORTED),
            || io::Error::from_raw_os_error(libc::EPIPE),
            || io::ErrorKind::ConnectionReset.into(),
            || io::ErrorKind::ConnectionAborted.into(),
            || io::ErrorKind::BrokenPipe.into(),
            || io::ErrorKind::UnexpectedEof.into(),
        ];
        for make in makers {
            let bare = NetError::Io(make());
            let wrapped = NetError::Io(make()).met_at(Phase::Headers, PEER);
            assert_eq!(wrapped.met(), Some((Phase::Headers, PEER)), "{bare}");
            assert_eq!(bare.met(), None, "{bare}");
            assert_eq!(wrapped.code(), bare.code());
            assert_eq!(wrapped.to_string(), bare.to_string());
            let (NetError::Io(inner), NetError::Io(plain)) = (&wrapped, &bare) else {
                panic!("both stay `Io`: {bare}");
            };
            assert_eq!(inner.kind(), plain.kind());
            assert!(inner.source().is_none() && plain.source().is_none());
        }
        // The kinds above name the same codes as their numbers do. Only a number whose kind says
        // something else shows that the code is the source's own.
        let ended = Ended {
            phase: Phase::Headers,
            peer: PEER.to_string(),
            source: io::Error::from_raw_os_error(libc::ENETUNREACH),
        };
        let carried = io::Error::new(io::ErrorKind::ConnectionReset, ended);
        assert_eq!(io_code(&carried), "ENETUNREACH");
    }

    #[test]
    fn a_handshakes_mark_replaces_a_reads_and_never_the_first_writes() {
        let reset = || NetError::Io(io::ErrorKind::ConnectionReset.into());
        let read = reset()
            .met_at(Phase::Headers, PEER)
            .met_at(Phase::Tls, "h:1");
        assert_eq!(read.met(), Some((Phase::Tls, PEER)));
        let write = reset()
            .met_at(Phase::Request, PEER)
            .met_at(Phase::Tls, "h:1");
        assert_eq!(write.met(), Some((Phase::Request, PEER)));
    }

    #[test]
    fn an_error_with_a_payload_of_its_own_is_handed_on_untouched() {
        let tls = io::Error::new(io::ErrorKind::ConnectionReset, rustls::Error::DecryptError);
        let tls = NetError::Io(tls).met_at(Phase::Connect, PEER);
        assert_eq!(tls.met(), None, "a TLS error");
        let NetError::Io(tls) = tls else {
            panic!("it stays `Io`");
        };
        assert!(tls.get_ref().is_some_and(|own| own.is::<rustls::Error>()));
        let text = || NetError::Io(io::Error::new(io::ErrorKind::UnexpectedEof, "a text"));
        assert_eq!(text().met_at(Phase::Tls, PEER).met(), None, "a text");
        let tunnel = text().met_at(Phase::Connect, PEER);
        assert_eq!(tunnel.met(), Some((Phase::Connect, PEER)));
        assert_eq!(tunnel.to_string(), text().to_string());
        let other = NetError::Io(io::ErrorKind::TimedOut.into()).met_at(Phase::Tls, PEER);
        assert_eq!(other.met(), None, "no end of a connection");
    }

    /// A stream whose peer has reset it: `sent` goes out first and lies unread when the other
    /// side is dropped. The wait asks for the peer's address, which a dead socket has not, and
    /// which leaves the socket's error for the write under test.
    fn reset_after(
        sent: impl FnOnce(&mut PeerStream<TcpStream>, &TcpStream),
    ) -> PeerStream<TcpStream> {
        let limit = Duration::from_secs(5);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (other, _) = listener.accept().unwrap();
        let raw = socket.try_clone().unwrap();
        let mut stream = PeerStream::new(socket, PEER.to_string());
        sent(&mut stream, &raw);
        other.set_read_timeout(Some(limit)).unwrap();
        assert_eq!(other.peek(&mut [0u8; 1]).unwrap(), 1);
        drop(other);
        let started = Instant::now();
        while raw.peer_addr().is_ok() {
            assert!(started.elapsed() < limit, "no reset came");
            std::thread::yield_now();
        }
        stream
    }

    #[test]
    fn only_the_first_write_is_marked_as_the_request() {
        let mut fresh = reset_after(|_, mut raw| raw.write_all(b"x").unwrap());
        let error = NetError::Io(fresh.write(b"y").unwrap_err());
        assert_eq!(error.met(), Some((Phase::Request, PEER)));
        assert_eq!(error.code(), "ECONNRESET");
        let mut used = reset_after(|stream, _| stream.write_all(b"x").unwrap());
        let error = NetError::Io(used.write(b"y").unwrap_err());
        assert_eq!(error.met(), None, "a later write");
        assert_eq!(error.code(), "ECONNRESET");
    }
}

/// Where a connection ended, played by listeners on 127.0.0.1.
#[cfg(test)]
mod met_tests {
    use super::*;
    use crate::client::{Client, ClientOptions, Request};
    use crate::http1::testutil::{Peer, TestServer};
    use crate::proxy::{ProxyConfig, base64_encode};
    use crate::tls::TlsConfig;
    use crate::url::Url;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection};
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpStream};
    use std::sync::Arc;
    use std::time::Duration;

    /// The limit of every wait of these tests.
    const LIMIT: Duration = Duration::from_secs(5);

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum End {
        /// The end of the stream; what the client sends is read, so that no reset follows.
        Close,
        /// A reset: the socket is dropped while bytes of the client lie unread in it.
        Reset,
    }

    fn end(mut peer: Peer, how: End) {
        match how {
            End::Close => {
                let _ = peer.stream.shutdown(Shutdown::Write);
                peer.hold_open();
            }
            End::Reset => {
                let _ = peer.stream.set_read_timeout(Some(LIMIT));
                let _ = peer.stream.peek(&mut [0u8; 1]);
            }
        }
    }

    fn failure(url: &str, proxy: Option<&str>, tls: Option<TlsConfig>) -> NetError {
        let client = Client::new(ClientOptions {
            connect_timeout: Some(LIMIT),
            idle_timeout: Some(LIMIT),
            proxy: proxy.map(|address| ProxyConfig::from_settings(Some(address), None)),
            tls,
            ..ClientOptions::default()
        });
        let request = Request::get(Url::parse(url).unwrap());
        client.send(request, &CancelToken::new()).unwrap_err()
    }

    fn reset_text() -> String {
        NetError::Io(io::Error::from_raw_os_error(libc::ECONNRESET)).to_string()
    }

    /// The proxy's address carries a user name and a password: neither may come back.
    #[test]
    fn an_ended_connection_says_where_it_was_met_and_who_was_dialed() {
        let tunnel_text = "UND_ERR_SOCKET the proxy closed the connection during the handshake";
        let bare_end = NetError::Io(io::ErrorKind::UnexpectedEof.into()).to_string();
        let cases = [
            (End::Close, "http", false, None, None),
            (
                End::Close,
                "https",
                false,
                Some(Phase::Tls),
                Some(&*bare_end),
            ),
            (End::Close, "http", true, None, None),
            (
                End::Close,
                "https",
                true,
                Some(Phase::Connect),
                Some(tunnel_text),
            ),
            (End::Reset, "http", false, Some(Phase::Headers), None),
            (End::Reset, "https", false, Some(Phase::Tls), None),
            (End::Reset, "http", true, Some(Phase::Headers), None),
            (End::Reset, "https", true, Some(Phase::Connect), None),
        ];
        let mut wrong = Vec::new();
        for (how, scheme, proxied, phase, text) in cases {
            let server = TestServer::start(move |peer| end(peer, how));
            let peer = format!("127.0.0.1:{}", server.addr.port());
            let error = if proxied {
                let url = format!("{scheme}://target.invalid/path?query=1");
                failure(&url, Some(&format!("http://name:word@{peer}")), None)
            } else {
                failure(&format!("{scheme}://{peer}/path?query=1"), None, None)
            };
            let case = format!("{how:?} {scheme} proxied {proxied}");
            let expected = phase.map(|phase| (phase, peer.as_str()));
            if error.met() != expected {
                wrong.push(format!("{case}: met {:?}, not {expected:?}", error.met()));
            }
            let (code, whole) = match how {
                End::Close => ("UND_ERR_SOCKET", text.map(str::to_string)),
                End::Reset => ("ECONNRESET", Some(reset_text())),
            };
            if error.code() != code {
                wrong.push(format!("{case}: code {}", error.code()));
            }
            if whole.is_some_and(|whole| error.to_string() != whole) {
                wrong.push(format!("{case}: text {error}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Reads one byte at a time, so that the handshake takes nothing of the request that follows.
    struct Bytewise(TcpStream);

    impl Read for Bytewise {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let count = out.len().min(1);
            self.0.read(&mut out[..count])
        }
    }

    impl Write for Bytewise {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.0.write(data)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    /// One DER element.
    fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        let mut out = vec![tag];
        match body.len() {
            short @ 0..=127 => out.push(short as u8),
            middle @ 128..=255 => out.extend([0x81, middle as u8]),
            long => out.extend([0x82, (long >> 8) as u8, long as u8]),
        }
        out.extend(body);
        out
    }

    /// A self-signed certificate for 127.0.0.1 with a fresh key: the server's side, and the
    /// client's side that trusts it.
    fn loopback_tls() -> (Arc<ServerConfig>, TlsConfig) {
        let random = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let ed25519 = der(0x30, &[&[0x06, 0x03, 0x2b, 0x65, 0x70]]);
        let common_name = der(
            0x30,
            &[&[0x06, 0x03, 0x55, 0x04, 0x03], &der(0x0c, &[b"loopback"])],
        );
        let name = der(0x30, &[&der(0x31, &[&common_name])]);
        let validity = der(
            0x30,
            &[
                &der(0x17, &[b"200101000000Z"]),
                &der(0x18, &[b"20990101000000Z"]),
            ],
        );
        let public = der(0x03, &[&[0], key.public_key().as_ref()]);
        let address = der(0x30, &[&der(0x87, &[&[127, 0, 0, 1]])]);
        let alt_name = der(
            0x30,
            &[&[0x06, 0x03, 0x55, 0x1d, 0x11], &der(0x04, &[&address])],
        );
        let body = der(
            0x30,
            &[
                &der(0xa0, &[&[0x02, 0x01, 0x02]]),
                &[0x02, 0x01, 0x01],
                &ed25519,
                &name,
                &validity,
                &name,
                &der(0x30, &[&ed25519, &public]),
                &der(0xa3, &[&der(0x30, &[&alt_name])]),
            ],
        );
        let signature = der(0x03, &[&[0], key.sign(&body).as_ref()]);
        let certificate = der(0x30, &[&body, &ed25519, &signature]);
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            base64_encode(&certificate)
        );
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(certificate)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8.as_ref().to_vec())),
            )
            .unwrap();
        let client = TlsConfig::new(Some(pem.as_bytes())).unwrap();
        (Arc::new(server), client)
    }

    /// The other side of the line: the handshake is done, so its mark must not stand. A plain end
    /// is an error with a text of its own, which is handed on untouched.
    #[test]
    fn an_end_after_the_tls_handshake_is_not_told_as_one_inside_it() {
        let (server_side, client_side) = loopback_tls();
        let mut wrong = Vec::new();
        for (how, phase, code) in [
            (End::Reset, Some(Phase::Headers), "ECONNRESET"),
            (End::Close, None, "UND_ERR_SOCKET"),
        ] {
            let config = server_side.clone();
            let (done, finished) = std::sync::mpsc::channel();
            let done = std::sync::Mutex::new(done);
            let server = TestServer::start(move |peer| {
                let mut session = ServerConnection::new(config.clone()).unwrap();
                let _ = peer.stream.set_read_timeout(Some(LIMIT));
                let mut stream = Bytewise(peer.stream.try_clone().unwrap());
                while session.is_handshaking() && session.complete_io(&mut stream).is_ok() {}
                let _ = done.lock().unwrap().send(!session.is_handshaking());
                drop(stream);
                end(peer, how);
            });
            let peer = format!("127.0.0.1:{}", server.addr.port());
            let error = failure(
                &format!("https://{peer}/path"),
                None,
                Some(client_side.clone()),
            );
            assert_eq!(finished.recv_timeout(LIMIT), Ok(true), "{how:?}: {error}");
            let expected = phase.map(|phase| (phase, peer.as_str()));
            if error.met() != expected || error.code() != code {
                wrong.push(format!(
                    "{how:?}: met {:?}, not {expected:?}; {error}",
                    error.met()
                ));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_follow_the_node_names() {
        let refused = io::Error::from_raw_os_error(libc::ECONNREFUSED);
        let err = NetError::Connect {
            target: "127.0.0.1:9".into(),
            source: refused,
        };
        assert_eq!(err.code(), "ECONNREFUSED");
        assert_eq!(
            NetError::Io(io::Error::from_raw_os_error(libc::ECONNRESET)).code(),
            "ECONNRESET"
        );
        assert_eq!(
            NetError::Io(io::ErrorKind::BrokenPipe.into()).code(),
            "EPIPE"
        );
        assert_eq!(
            NetError::Io(io::ErrorKind::UnexpectedEof.into()).code(),
            "UND_ERR_SOCKET"
        );
        assert_eq!(
            NetError::Dns {
                host: "x".into(),
                message: "m".into()
            }
            .code(),
            "ENOTFOUND"
        );
        assert_eq!(NetError::Timeout(Phase::Connect).code(), "ETIMEDOUT");
        assert_eq!(NetError::Cancelled(CancelReason::User).code(), "ABORT_ERR");
        let tls = NetError::Tls {
            code: "CERT_HAS_EXPIRED",
            message: "expired".into(),
        };
        assert_eq!(tls.code(), "CERT_HAS_EXPIRED");
        assert!(tls.is_tls());
    }

    #[test]
    fn connect_without_an_errno_still_reports_a_connect_code() {
        let err = NetError::Connect {
            target: "h:1".into(),
            source: io::Error::other("no route"),
        };
        assert_eq!(err.code(), "ECONNREFUSED");
    }

    #[test]
    fn display_texts_are_stable() {
        assert_eq!(
            NetError::Timeout(Phase::Body).to_string(),
            "The response body timed out"
        );
        assert_eq!(
            NetError::Timeout(Phase::Dns).to_string(),
            "The dns lookup timed out"
        );
        assert_eq!(
            NetError::Status {
                status: 429,
                status_text: "Too Many Requests".into()
            }
            .to_string(),
            "HTTP status 429 Too Many Requests"
        );
        assert_eq!(
            NetError::Status {
                status: 599,
                status_text: String::new()
            }
            .to_string(),
            "HTTP status 599"
        );
        assert_eq!(
            NetError::TooLarge { limit: 10 }.to_string(),
            "Response body exceeds the limit of 10 bytes"
        );
        assert_eq!(
            NetError::Cancelled(CancelReason::User).to_string(),
            "The operation was aborted: cancelled by the user"
        );
        assert_eq!(
            NetError::InvalidUrl("x".into()).to_string(),
            "Invalid URL: x"
        );
    }

    #[test]
    fn conversions_keep_cancellation_distinguishable() {
        let err: NetError = RtError::Cancelled(CancelReason::Shutdown).into();
        assert!(err.is_cancelled());
        let err: NetError = RtError::Io(io::ErrorKind::TimedOut.into()).into();
        assert_eq!(err.code(), "ETIMEDOUT");
        let err: NetError = io::Error::from(io::ErrorKind::ConnectionReset).into();
        assert!(!err.is_cancelled() && !err.is_timeout());
        let err: NetError = RtError::Other("boom".into()).into();
        assert_eq!(err.to_string(), "HTTP protocol error: boom");
    }

    #[test]
    fn io_error_after_a_fired_token_is_a_cancellation() {
        let token = CancelToken::new();
        let plain = NetError::from_io_checked(io::ErrorKind::ConnectionReset.into(), &token);
        assert!(matches!(plain, NetError::Io(_)));
        token.cancel(CancelReason::User);
        let cancelled = NetError::from_io_checked(io::ErrorKind::ConnectionReset.into(), &token);
        assert!(matches!(cancelled, NetError::Cancelled(CancelReason::User)));
    }

    #[test]
    fn source_exposes_the_io_error() {
        use std::error::Error;
        let err = NetError::Io(io::ErrorKind::BrokenPipe.into());
        assert!(err.source().is_some());
        assert!(NetError::Protocol("x".into()).source().is_none());
    }
}
