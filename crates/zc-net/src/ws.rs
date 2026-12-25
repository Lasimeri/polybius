//! RFC 6455 WebSocket: handshake math, frames, masking, fragmentation, control frames.
//!
//! Replaces the `ws` package that ZCodium uses on both sides of a socket (the Chrome DevTools
//! client in `adapters/src/browser`, the bot long connections, and the `@hono/node-ws` server in
//! `packages/server/src/http.ts`). No extensions are negotiated (no `permessage-deflate`).

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use zc_rt::CancelToken;
use zc_rt::poll::Interest;

use crate::client::{Client, Redirect, Request};
use crate::error::{NetError, NetResult, Phase};
use crate::headers::Headers;
use crate::http1::{Io as SocketIo, Upgraded};
use crate::proxy::base64_encode;
use crate::server::{IncomingRequest, ResponseWriter};
use crate::url::Url;

/// The GUID that is appended to `Sec-WebSocket-Key` before hashing (RFC 6455 section 1.3).
pub const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// The `Sec-WebSocket-Accept` value for a client's `Sec-WebSocket-Key`.
pub fn accept_key(client_key: &str) -> String {
    let mut context = digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY);
    context.update(client_key.trim().as_bytes());
    context.update(WS_GUID.as_bytes());
    base64_encode(context.finish().as_ref())
}

/// Fills `buf` from the operating system's random source.
pub(crate) fn fill_random(buf: &mut [u8]) -> io::Result<()> {
    SystemRandom::new()
        .fill(buf)
        .map_err(|_| io::Error::other("the system random source failed"))
}

/// A fresh `Sec-WebSocket-Key`: 16 random bytes in base64.
pub fn new_client_key() -> io::Result<String> {
    let mut nonce = [0u8; 16];
    fill_random(&mut nonce)?;
    Ok(base64_encode(&nonce))
}

// ---------------------------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------------------------

/// A frame opcode (RFC 6455 section 5.2). Reserved opcodes are rejected by the decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    /// A continuation of a fragmented message.
    Continuation,
    /// A text message (UTF-8).
    Text,
    /// A binary message.
    Binary,
    /// A close frame.
    Close,
    /// A ping.
    Ping,
    /// A pong.
    Pong,
}

impl Opcode {
    /// The wire value.
    pub fn to_u8(self) -> u8 {
        match self {
            Opcode::Continuation => 0x0,
            Opcode::Text => 0x1,
            Opcode::Binary => 0x2,
            Opcode::Close => 0x8,
            Opcode::Ping => 0x9,
            Opcode::Pong => 0xA,
        }
    }

    /// The opcode for a wire value, `None` for the reserved ones.
    pub fn from_u8(value: u8) -> Option<Opcode> {
        match value {
            0x0 => Some(Opcode::Continuation),
            0x1 => Some(Opcode::Text),
            0x2 => Some(Opcode::Binary),
            0x8 => Some(Opcode::Close),
            0x9 => Some(Opcode::Ping),
            0xA => Some(Opcode::Pong),
            _ => None,
        }
    }

    /// True for close, ping and pong.
    pub fn is_control(self) -> bool {
        matches!(self, Opcode::Close | Opcode::Ping | Opcode::Pong)
    }
}

/// The debug text of something that came over a connection: its length in bytes, never the
/// payload (it is the text of a conversation, and a peer can echo a key in it).
pub(crate) struct Length(pub(crate) usize);

impl std::fmt::Debug for Length {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// One decoded frame, already unmasked. Its debug text names the payload by its length.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    /// Final fragment of its message.
    pub fin: bool,
    /// What the frame carries.
    pub opcode: Opcode,
    /// The unmasked payload.
    pub payload: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("fin", &self.fin)
            .field("opcode", &self.opcode)
            .field("payload", &Length(self.payload.len()))
            .finish()
    }
}

/// A violation of the framing rules. Each maps to the close code the peer should be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// RSV1 to RSV3 set although no extension was negotiated.
    ReservedBits,
    /// A reserved opcode.
    UnknownOpcode(u8),
    /// A control frame with FIN clear.
    FragmentedControl,
    /// A control frame longer than 125 bytes.
    ControlTooLong,
    /// A server frame carried a mask.
    MaskedServerFrame,
    /// A client frame carried no mask.
    UnmaskedClientFrame,
    /// A 126 or 127 length form used for a length that fits a shorter form, or with the top
    /// bit of a 64-bit length set.
    BadLength,
    /// The frame or message exceeds the configured limit.
    TooLarge {
        /// The declared or accumulated size.
        size: u64,
        /// The limit.
        limit: usize,
    },
    /// A continuation frame with no message to continue.
    UnexpectedContinuation,
    /// A new text or binary frame while a fragmented message is still open.
    InterleavedMessage,
    /// A text message or close reason that is not UTF-8.
    InvalidUtf8,
    /// A close frame with one payload byte or an unusable status code.
    BadClose,
}

impl FrameError {
    /// The close status code to answer with (RFC 6455 section 7.4.1).
    pub fn close_code(&self) -> u16 {
        match self {
            FrameError::TooLarge { .. } => 1009,
            FrameError::InvalidUtf8 => 1007,
            _ => 1002,
        }
    }
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::ReservedBits => f.write_str("WebSocket frame with reserved bits set"),
            FrameError::UnknownOpcode(code) => write!(f, "WebSocket frame with opcode {code:#x}"),
            FrameError::FragmentedControl => f.write_str("fragmented WebSocket control frame"),
            FrameError::ControlTooLong => f.write_str("WebSocket control frame over 125 bytes"),
            FrameError::MaskedServerFrame => f.write_str("masked WebSocket frame from the server"),
            FrameError::UnmaskedClientFrame => {
                f.write_str("unmasked WebSocket frame from the client")
            }
            FrameError::BadLength => f.write_str("WebSocket frame with a non-minimal length"),
            FrameError::TooLarge { size, limit } => {
                write!(
                    f,
                    "WebSocket message of {size} bytes exceeds the limit of {limit}"
                )
            }
            FrameError::UnexpectedContinuation => {
                f.write_str("WebSocket continuation frame without a message")
            }
            FrameError::InterleavedMessage => {
                f.write_str("WebSocket data frame inside a fragmented message")
            }
            FrameError::InvalidUtf8 => f.write_str("WebSocket text is not valid UTF-8"),
            FrameError::BadClose => f.write_str("malformed WebSocket close frame"),
        }
    }
}

impl std::error::Error for FrameError {}

fn apply_mask(data: &mut [u8], mask: [u8; 4]) {
    for (index, byte) in data.iter_mut().enumerate() {
        *byte ^= mask[index & 3];
    }
}

/// Appends one frame to `out`. With `mask` the payload is masked and the MASK bit set (clients
/// must mask, servers must not).
pub fn encode_frame(
    out: &mut Vec<u8>,
    fin: bool,
    opcode: Opcode,
    payload: &[u8],
    mask: Option<[u8; 4]>,
) {
    out.reserve(payload.len() + 14);
    out.push(u8::from(fin) << 7 | opcode.to_u8());
    let mask_bit = if mask.is_some() { 0x80 } else { 0 };
    let len = payload.len();
    if len < 126 {
        out.push(mask_bit | len as u8);
    } else if len <= usize::from(u16::MAX) {
        out.push(mask_bit | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(mask_bit | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    match mask {
        Some(key) => {
            out.extend_from_slice(&key);
            let start = out.len();
            out.extend_from_slice(payload);
            apply_mask(&mut out[start..], key);
        }
        None => out.extend_from_slice(payload),
    }
}

/// Which end of the connection decodes: a client decodes unmasked server frames, a server
/// decodes masked client frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// This side opened the connection.
    Client,
    /// This side accepted the connection.
    Server,
}

/// Incremental frame decoder: push bytes as they arrive, pull complete frames. Its debug text
/// names the buffer by its length.
pub struct FrameDecoder {
    role: Role,
    buf: Vec<u8>,
    start: usize,
    max_payload: usize,
}

impl std::fmt::Debug for FrameDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameDecoder")
            .field("role", &self.role)
            .field("buf", &Length(self.buf.len()))
            .field("start", &self.start)
            .field("max_payload", &self.max_payload)
            .finish()
    }
}

impl FrameDecoder {
    /// A decoder for the given role that rejects frames with a payload over `max_payload` bytes.
    pub fn new(role: Role, max_payload: usize) -> Self {
        FrameDecoder {
            role,
            buf: Vec::new(),
            start: 0,
            max_payload,
        }
    }

    /// Adds received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        if self.start > 0 && self.start == self.buf.len() {
            self.buf.clear();
            self.start = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Bytes received but not yet returned as a frame.
    pub fn buffered(&self) -> usize {
        self.buf.len() - self.start
    }

    /// The next complete frame, `Ok(None)` when more bytes are needed. Header rules are checked
    /// as soon as the header is complete, before the payload has arrived.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        let avail = &self.buf[self.start..];
        if avail.len() < 2 {
            return Ok(None);
        }
        let (b0, b1) = (avail[0], avail[1]);
        if b0 & 0x70 != 0 {
            return Err(FrameError::ReservedBits);
        }
        let opcode = Opcode::from_u8(b0 & 0x0f).ok_or(FrameError::UnknownOpcode(b0 & 0x0f))?;
        let fin = b0 & 0x80 != 0;
        let masked = b1 & 0x80 != 0;
        match (self.role, masked) {
            (Role::Client, true) => return Err(FrameError::MaskedServerFrame),
            (Role::Server, false) => return Err(FrameError::UnmaskedClientFrame),
            _ => {}
        }
        let (len, mut offset) = match b1 & 0x7f {
            126 => {
                if avail.len() < 4 {
                    return Ok(None);
                }
                let len = u64::from(u16::from_be_bytes([avail[2], avail[3]]));
                if len < 126 {
                    return Err(FrameError::BadLength);
                }
                (len, 4)
            }
            127 => {
                if avail.len() < 10 {
                    return Ok(None);
                }
                let mut raw = [0u8; 8];
                raw.copy_from_slice(&avail[2..10]);
                let len = u64::from_be_bytes(raw);
                if len >> 63 != 0 || len <= u64::from(u16::MAX) {
                    return Err(FrameError::BadLength);
                }
                (len, 10)
            }
            short => (u64::from(short), 2),
        };
        if opcode.is_control() {
            if !fin {
                return Err(FrameError::FragmentedControl);
            }
            if len > 125 {
                return Err(FrameError::ControlTooLong);
            }
        }
        if len > self.max_payload as u64 {
            return Err(FrameError::TooLarge {
                size: len,
                limit: self.max_payload,
            });
        }
        let len = len as usize;
        let mask = if masked {
            if avail.len() < offset + 4 {
                return Ok(None);
            }
            let key = [
                avail[offset],
                avail[offset + 1],
                avail[offset + 2],
                avail[offset + 3],
            ];
            offset += 4;
            Some(key)
        } else {
            None
        };
        if avail.len() < offset + len {
            return Ok(None);
        }
        let mut payload = avail[offset..offset + len].to_vec();
        if let Some(key) = mask {
            apply_mask(&mut payload, key);
        }
        self.start += offset + len;
        if self.start > 8192 && self.start * 2 > self.buf.len() {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        Ok(Some(Frame {
            fin,
            opcode,
            payload,
        }))
    }
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

/// The status code and reason of a close frame. Its debug text names the reason by its length.
#[derive(Clone, PartialEq, Eq)]
pub struct CloseFrame {
    /// The status code (RFC 6455 section 7.4).
    pub code: u16,
    /// The reason text, possibly empty.
    pub reason: String,
}

impl std::fmt::Debug for CloseFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloseFrame")
            .field("code", &self.code)
            .field("reason", &Length(self.reason.len()))
            .finish()
    }
}

/// A complete message received from the peer. Its debug text is the kind and the length.
#[derive(Clone, PartialEq, Eq)]
pub enum Message {
    /// A text message.
    Text(String),
    /// A binary message.
    Binary(Vec<u8>),
    /// A ping (the connection has already queued the pong).
    Ping(Vec<u8>),
    /// A pong.
    Pong(Vec<u8>),
    /// The peer's close frame; `None` when it carried no status.
    Close(Option<CloseFrame>),
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, length) = match self {
            Message::Text(text) => ("Text", text.len()),
            Message::Binary(payload) => ("Binary", payload.len()),
            Message::Ping(payload) => ("Ping", payload.len()),
            Message::Pong(payload) => ("Pong", payload.len()),
            Message::Close(close) => return f.debug_tuple("Close").field(close).finish(),
        };
        f.debug_tuple(kind).field(&Length(length)).finish()
    }
}

/// True for the status codes that may appear in a close frame on the wire.
pub fn is_valid_close_code(code: u16) -> bool {
    matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
}

/// The payload of a close frame.
pub fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(2 + reason.len().min(123));
    payload.extend_from_slice(&code.to_be_bytes());
    let mut end = reason.len().min(123);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    payload.extend_from_slice(&reason.as_bytes()[..end]);
    payload
}

fn parse_close(payload: &[u8]) -> Result<Option<CloseFrame>, FrameError> {
    match payload.len() {
        0 => Ok(None),
        1 => Err(FrameError::BadClose),
        _ => {
            let code = u16::from_be_bytes([payload[0], payload[1]]);
            if !is_valid_close_code(code) {
                return Err(FrameError::BadClose);
            }
            let reason = std::str::from_utf8(&payload[2..]).map_err(|_| FrameError::InvalidUtf8)?;
            Ok(Some(CloseFrame {
                code,
                reason: reason.to_string(),
            }))
        }
    }
}

/// Joins fragments into messages and validates them. Its debug text names the joined part by
/// its length.
pub struct Assembler {
    max_message: usize,
    partial: Option<(bool, Vec<u8>)>,
}

impl std::fmt::Debug for Assembler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let partial = self.partial.as_ref();
        f.debug_struct("Assembler")
            .field("max_message", &self.max_message)
            .field(
                "partial",
                &partial.map(|(is_text, payload)| (is_text, Length(payload.len()))),
            )
            .finish()
    }
}

impl Assembler {
    /// An assembler that rejects messages over `max_message` bytes.
    pub fn new(max_message: usize) -> Self {
        Assembler {
            max_message,
            partial: None,
        }
    }

    /// Feeds one frame. Control frames may arrive between the fragments of a message and are
    /// returned at once; a data message is returned when its final fragment arrives.
    pub fn push(&mut self, frame: Frame) -> Result<Option<Message>, FrameError> {
        match frame.opcode {
            Opcode::Ping => Ok(Some(Message::Ping(frame.payload))),
            Opcode::Pong => Ok(Some(Message::Pong(frame.payload))),
            Opcode::Close => parse_close(&frame.payload).map(|close| Some(Message::Close(close))),
            Opcode::Text | Opcode::Binary => {
                if self.partial.is_some() {
                    return Err(FrameError::InterleavedMessage);
                }
                let text = frame.opcode == Opcode::Text;
                self.check_size(frame.payload.len())?;
                if frame.fin {
                    return finish(text, frame.payload).map(Some);
                }
                self.partial = Some((text, frame.payload));
                Ok(None)
            }
            Opcode::Continuation => {
                let Some((text, mut data)) = self.partial.take() else {
                    return Err(FrameError::UnexpectedContinuation);
                };
                self.check_size(data.len() + frame.payload.len())?;
                data.extend_from_slice(&frame.payload);
                if frame.fin {
                    return finish(text, data).map(Some);
                }
                self.partial = Some((text, data));
                Ok(None)
            }
        }
    }

    fn check_size(&self, size: usize) -> Result<(), FrameError> {
        if size > self.max_message {
            return Err(FrameError::TooLarge {
                size: size as u64,
                limit: self.max_message,
            });
        }
        Ok(())
    }
}

fn finish(text: bool, data: Vec<u8>) -> Result<Message, FrameError> {
    if !text {
        return Ok(Message::Binary(data));
    }
    String::from_utf8(data)
        .map(Message::Text)
        .map_err(|_| FrameError::InvalidUtf8)
}

// ---------------------------------------------------------------------------------------------
// The connection
// ---------------------------------------------------------------------------------------------

/// A connected byte stream a [`WebSocket`] can run on: plain TCP, or TLS over TCP. The socket
/// underneath is used to wait for data without holding the connection's lock, to set timeouts
/// and to shut the connection down from another thread.
pub trait Transport: Read + Write + Send + 'static {
    /// The TCP socket underneath.
    fn socket(&self) -> &TcpStream;
}

impl Transport for TcpStream {
    fn socket(&self) -> &TcpStream {
        self
    }
}

/// Settings of a WebSocket connection, client or server. Its debug text names the sub-protocols
/// by their count and lengths: a client can put a token there.
#[derive(Clone)]
pub struct WsOptions {
    /// The largest message (and frame) accepted; a bigger one closes the connection with 1009.
    pub max_message_bytes: usize,
    /// How long a send may block on a peer that does not read.
    pub write_timeout: Duration,
    /// How long [`WebSocket::close`] waits for the peer's close frame.
    pub close_timeout: Duration,
    /// Client: the limit for connecting and for the server's `101` answer.
    pub handshake_timeout: Duration,
    /// Client: the sub-protocols to offer, in order of preference. Server: the sub-protocols
    /// that are supported; the first one the client offered is selected.
    pub protocols: Vec<String>,
    /// Client: extra handshake headers (the fields that define the upgrade cannot be replaced).
    pub headers: Headers,
    /// Client: the `Origin` header to send.
    pub origin: Option<String>,
    /// Server: the origins that may connect; `None` accepts any (also requests without one).
    pub allowed_origins: Option<Vec<String>>,
}

impl std::fmt::Debug for WsOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let protocols: Vec<Length> = self.protocols.iter().map(|p| Length(p.len())).collect();
        f.debug_struct("WsOptions")
            .field("max_message_bytes", &self.max_message_bytes)
            .field("write_timeout", &self.write_timeout)
            .field("close_timeout", &self.close_timeout)
            .field("handshake_timeout", &self.handshake_timeout)
            .field(
                "protocols",
                &format_args!("{} {protocols:?}", protocols.len()),
            )
            .field("headers", &self.headers)
            .field("origin", &self.origin)
            .field("allowed_origins", &self.allowed_origins)
            .finish()
    }
}

impl Default for WsOptions {
    fn default() -> Self {
        WsOptions {
            max_message_bytes: 16 * 1024 * 1024,
            write_timeout: Duration::from_secs(30),
            close_timeout: Duration::from_secs(1),
            handshake_timeout: Duration::from_secs(30),
            protocols: Vec::new(),
            headers: Headers::new(),
            origin: None,
            allowed_origins: None,
        }
    }
}

/// How long one wait for readability lasts before the cancel token is looked at again.
const WAIT_SLICE: Duration = Duration::from_millis(25);
/// The read timeout of the socket while the connection's lock is held.
const READ_SLICE: Duration = Duration::from_millis(5);
/// The write timeout of one `write` call; sends retry until `write_timeout`.
const WRITE_SLICE: Duration = Duration::from_millis(100);

struct Io {
    transport: Box<dyn Transport>,
    role: Role,
    decoder: FrameDecoder,
    assembler: Assembler,
    scratch: Vec<u8>,
    out: Vec<u8>,
    write_timeout: Duration,
    sent_close: bool,
    received_close: bool,
    eof: bool,
    dead: bool,
}

fn closed_error() -> NetError {
    NetError::Io(io::Error::new(
        io::ErrorKind::NotConnected,
        "the WebSocket is closed",
    ))
}

fn is_would_block(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

impl Io {
    fn kill(&mut self) {
        self.dead = true;
        let _ = self.transport.socket().shutdown(Shutdown::Both);
    }

    /// Reads what the socket has right now (at most `READ_SLICE` of waiting) into the decoder.
    /// True when bytes came in. The read repeats while it fills the buffer, so that nothing a
    /// TLS layer holds back stays behind unnoticed.
    fn pump(&mut self, cancel: &CancelToken) -> NetResult<bool> {
        let mut got = false;
        loop {
            match self.transport.read(&mut self.scratch) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(got);
                }
                Ok(count) => {
                    self.decoder.push(&self.scratch[..count]);
                    got = true;
                    if count < self.scratch.len() {
                        return Ok(true);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if is_would_block(&err) => return Ok(got),
                Err(err) => {
                    self.kill();
                    return Err(NetError::from_io_checked(err, cancel));
                }
            }
        }
    }

    /// Writes one frame, masked when this side is the client.
    fn write_frame(&mut self, opcode: Opcode, payload: &[u8]) -> NetResult<()> {
        let mask = match self.role {
            Role::Client => {
                let mut key = [0u8; 4];
                fill_random(&mut key)?;
                Some(key)
            }
            Role::Server => None,
        };
        self.out.clear();
        encode_frame(&mut self.out, true, opcode, payload, mask);
        let deadline = Instant::now() + self.write_timeout;
        let mut sent = 0;
        while sent < self.out.len() {
            match self.transport.write(&self.out[sent..]) {
                Ok(0) => {
                    self.kill();
                    return Err(NetError::Io(io::ErrorKind::WriteZero.into()));
                }
                Ok(count) => sent += count,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if is_would_block(&err) => {
                    if Instant::now() >= deadline {
                        self.kill();
                        return Err(NetError::Timeout(Phase::Request));
                    }
                }
                Err(err) => {
                    self.kill();
                    return Err(NetError::Io(err));
                }
            }
        }
        loop {
            match self.transport.flush() {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if is_would_block(&err) && Instant::now() < deadline => {}
                Err(err) => {
                    self.kill();
                    return Err(if is_would_block(&err) {
                        NetError::Timeout(Phase::Request)
                    } else {
                        NetError::Io(err)
                    });
                }
            }
        }
    }

    /// Answers a protocol violation with the matching close code, then drops the connection.
    fn fail(&mut self, err: &FrameError) -> NetError {
        if !self.sent_close && !self.dead {
            let payload = close_payload(err.close_code(), "");
            let _ = self.write_frame(Opcode::Close, &payload);
            self.sent_close = true;
        }
        self.kill();
        NetError::Protocol(err.to_string())
    }

    /// The next complete message, with the automatic answers (pong for ping, close for close).
    fn next_message(&mut self) -> NetResult<Option<Message>> {
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => return Ok(None),
                Err(err) => return Err(self.fail(&err)),
            };
            let message = match self.assembler.push(frame) {
                Ok(None) => continue,
                Ok(Some(message)) => message,
                Err(err) => return Err(self.fail(&err)),
            };
            match &message {
                Message::Ping(payload) if !self.sent_close => {
                    self.write_frame(Opcode::Pong, payload)?;
                }
                Message::Close(close) => {
                    self.received_close = true;
                    if !self.sent_close {
                        let payload = match close {
                            Some(close) => close_payload(close.code, ""),
                            None => Vec::new(),
                        };
                        self.sent_close = true;
                        // The peer may already be gone; the close it sent is what the caller sees.
                        let _ = self.write_frame(Opcode::Close, &payload);
                    }
                }
                _ => {}
            }
            return Ok(Some(message));
        }
    }
}

/// A WebSocket connection (client or server side). All methods take `&self`, so one thread can
/// block in [`WebSocket::recv`] while others send; share it with an `Arc`.
pub struct WebSocket {
    io: Mutex<Io>,
    socket: TcpStream,
    fd: RawFd,
    senders: AtomicUsize,
    protocol: Option<String>,
    close_timeout: Duration,
}

impl std::fmt::Debug for WebSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebSocket")
            .field("fd", &self.fd)
            .field("protocol", &self.protocol)
            .finish()
    }
}

impl Drop for WebSocket {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

impl WebSocket {
    /// Wraps a connection on which the opening handshake is done. `leftover` holds the bytes
    /// that were read beyond the handshake (the first frames, if the peer sent any early).
    pub fn from_transport<T: Transport>(
        transport: T,
        role: Role,
        leftover: &[u8],
        protocol: Option<String>,
        options: &WsOptions,
    ) -> NetResult<WebSocket> {
        let socket = transport.socket().try_clone()?;
        let fd = socket.as_raw_fd();
        socket.set_read_timeout(Some(READ_SLICE))?;
        socket.set_write_timeout(Some(WRITE_SLICE))?;
        let mut decoder = FrameDecoder::new(role, options.max_message_bytes);
        decoder.push(leftover);
        let io = Io {
            transport: Box::new(transport),
            role,
            decoder,
            assembler: Assembler::new(options.max_message_bytes),
            scratch: vec![0u8; 16 * 1024],
            out: Vec::new(),
            write_timeout: options.write_timeout,
            sent_close: false,
            received_close: false,
            eof: false,
            dead: false,
        };
        Ok(WebSocket {
            io: Mutex::new(io),
            socket,
            fd,
            senders: AtomicUsize::new(0),
            protocol,
            close_timeout: options.close_timeout,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Io> {
        self.io
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The sub-protocol that was agreed on, if any.
    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }

    /// True once the connection is closed or failed.
    pub fn is_closed(&self) -> bool {
        let io = self.lock();
        io.dead || (io.sent_close && io.received_close)
    }

    /// Drops the connection at once, from any thread: a blocked [`WebSocket::recv`] returns.
    pub fn abort(&self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }

    fn send_frame(&self, opcode: Opcode, payload: &[u8]) -> NetResult<()> {
        self.senders.fetch_add(1, Ordering::SeqCst);
        let mut io = self.lock();
        self.senders.fetch_sub(1, Ordering::SeqCst);
        if io.dead || io.sent_close {
            return Err(closed_error());
        }
        io.write_frame(opcode, payload)
    }

    /// Sends a text message.
    pub fn send_text(&self, text: &str) -> NetResult<()> {
        self.send_frame(Opcode::Text, text.as_bytes())
    }

    /// Sends a binary message.
    pub fn send_binary(&self, data: &[u8]) -> NetResult<()> {
        self.send_frame(Opcode::Binary, data)
    }

    /// Sends a ping (at most 125 bytes); the peer's pong arrives as [`Message::Pong`].
    pub fn send_ping(&self, payload: &[u8]) -> NetResult<()> {
        if payload.len() > 125 {
            return Err(NetError::Protocol(
                "a ping carries at most 125 bytes".into(),
            ));
        }
        self.send_frame(Opcode::Ping, payload)
    }

    /// Waits for the next message. A ping is answered before it is returned, and the peer's close
    /// frame is answered before [`Message::Close`] is returned; after that, `recv` fails. Returns
    /// `Cancelled` within about 25 ms of the token firing and leaves the connection usable.
    pub fn recv(&self, cancel: &CancelToken) -> NetResult<Message> {
        let mut must_pump = true;
        loop {
            cancel.check()?;
            {
                let mut io = self.lock();
                if let Some(message) = io.next_message()? {
                    return Ok(message);
                }
                if io.received_close || io.dead {
                    return Err(closed_error());
                }
                if io.eof {
                    io.kill();
                    return Err(NetError::from_io_checked(
                        io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "the connection closed without a WebSocket close frame",
                        ),
                        cancel,
                    ));
                }
                if must_pump {
                    must_pump = false;
                    if io.pump(cancel)? {
                        continue;
                    }
                }
            }
            if self.senders.load(Ordering::SeqCst) > 0 {
                thread::yield_now();
            }
            let ready = zc_rt::poll::poll_fds(&[(self.fd, Interest::Read)], Some(WAIT_SLICE))?;
            if ready.iter().any(|entry| entry.can_read()) {
                must_pump = true;
            }
        }
    }

    /// Closes the connection: sends a close frame with `code` and `reason`, waits up to
    /// [`WsOptions::close_timeout`] for the peer's close frame, then shuts the socket down.
    /// Messages that arrive meanwhile are dropped.
    pub fn close(&self, code: u16, reason: &str) -> NetResult<()> {
        if !is_valid_close_code(code) {
            return Err(NetError::Protocol(format!(
                "{code} is not a valid WebSocket close code"
            )));
        }
        let deadline = Instant::now() + self.close_timeout;
        let outcome = {
            let mut io = self.lock();
            if io.dead || io.sent_close {
                Ok(())
            } else {
                io.sent_close = true;
                io.write_frame(Opcode::Close, &close_payload(code, reason))
            }
        };
        let never = CancelToken::new();
        let mut must_pump = true;
        while outcome.is_ok() {
            {
                let mut io = self.lock();
                if io.dead || io.received_close || io.eof {
                    break;
                }
                match io.next_message() {
                    Ok(Some(_)) => continue,
                    Ok(None) => {}
                    Err(_) => break,
                }
                if must_pump {
                    must_pump = false;
                    if io.pump(&never).unwrap_or(false) {
                        continue;
                    }
                }
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let ready =
                zc_rt::poll::poll_fds(&[(self.fd, Interest::Read)], Some(left.min(WAIT_SLICE)))?;
            if ready.iter().any(|entry| entry.can_read()) {
                must_pump = true;
            }
        }
        self.lock().kill();
        outcome
    }
}

// ---------------------------------------------------------------------------------------------
// Handshake: server side
// ---------------------------------------------------------------------------------------------

/// True for 16 bytes of base64 (the shape of a `Sec-WebSocket-Key`).
fn is_valid_key(key: &str) -> bool {
    key.len() == 24
        && key.ends_with("==")
        && key[..22]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
        && matches!(key.as_bytes()[21], b'A' | b'Q' | b'g' | b'w')
}

/// Answers a handshake that is refused with `status` and returns the error for the handler.
fn refuse(response: &mut ResponseWriter<'_>, status: u16, text: &str) -> NetError {
    response.status(status);
    let _ = response.send_text(text);
    NetError::Protocol(format!("WebSocket upgrade refused: {text}"))
}

/// Completes the server side of the opening handshake on a request that asks for an upgrade:
/// checks it, answers `101` and returns the connection. A request that is not a valid upgrade
/// is answered with `400`, `403` (origin) or `426` (version) and fails with
/// `NetError::Protocol`. On success the HTTP connection belongs to the returned
/// [`WebSocket`]; the handler runs the conversation and returns when it is over.
pub fn accept(
    request: &mut IncomingRequest<'_>,
    response: &mut ResponseWriter<'_>,
    options: &WsOptions,
) -> NetResult<WebSocket> {
    if !request.method.eq_ignore_ascii_case("GET") || !request.is_http11() {
        response.header("Allow", "GET");
        return Err(refuse(
            response,
            405,
            "a WebSocket upgrade must be a GET request",
        ));
    }
    let headers = &request.headers;
    if !headers.has_token("connection", "upgrade") || !headers.has_token("upgrade", "websocket") {
        return Err(refuse(response, 400, "this is a WebSocket endpoint"));
    }
    if headers.get("sec-websocket-version").map(str::trim) != Some("13") {
        response.header("Sec-WebSocket-Version", "13");
        return Err(refuse(response, 426, "unsupported WebSocket version"));
    }
    let Some(key) = headers
        .get("sec-websocket-key")
        .map(str::trim)
        .filter(|key| is_valid_key(key))
    else {
        return Err(refuse(
            response,
            400,
            "missing or malformed Sec-WebSocket-Key",
        ));
    };
    let key = key.to_string();
    if let Some(allowed) = &options.allowed_origins {
        let origin = headers.get("origin").map(str::trim);
        if origin.is_some_and(|origin| !allowed.iter().any(|ok| ok.eq_ignore_ascii_case(origin))) {
            return Err(refuse(response, 403, "origin not allowed"));
        }
    }
    // The client's order of preference decides; its spelling is echoed back.
    let protocol = headers
        .get_all("sec-websocket-protocol")
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .find(|theirs| {
            !theirs.is_empty()
                && options
                    .protocols
                    .iter()
                    .any(|ours| ours.eq_ignore_ascii_case(theirs))
        })
        .map(str::to_string);
    let mut head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {}\r\n",
        accept_key(&key)
    );
    if let Some(protocol) = &protocol {
        head.push_str(&format!("Sec-WebSocket-Protocol: {protocol}\r\n"));
    }
    head.push_str("\r\n");
    let leftover = request.take_upgrade_leftover();
    let stream = response.take_upgrade_stream()?;
    response.write_raw(head.as_bytes())?;
    WebSocket::from_transport(stream, Role::Server, &leftover, protocol, options)
}

// ---------------------------------------------------------------------------------------------
// Handshake: client side
// ---------------------------------------------------------------------------------------------

/// The fields that make a request an upgrade; the caller's extra headers cannot replace them.
const RESERVED_HEADERS: [&str; 7] = [
    "host",
    "upgrade",
    "connection",
    "sec-websocket-key",
    "sec-websocket-version",
    "sec-websocket-protocol",
    "sec-websocket-extensions",
];

/// The headers of the opening handshake request for `key`.
pub fn client_handshake_headers(key: &str, options: &WsOptions) -> Headers {
    let mut headers = Headers::new();
    headers.append("Upgrade", "websocket");
    headers.append("Connection", "Upgrade");
    headers.append("Sec-WebSocket-Key", key);
    headers.append("Sec-WebSocket-Version", "13");
    if !options.protocols.is_empty() {
        headers.append("Sec-WebSocket-Protocol", options.protocols.join(", "));
    }
    if let Some(origin) = &options.origin {
        headers.append("Origin", origin.as_str());
    }
    for (name, value) in options.headers.iter() {
        if !RESERVED_HEADERS
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
        {
            headers.append(name, value);
        }
    }
    headers
}

impl Transport for Upgraded {
    fn socket(&self) -> &TcpStream {
        SocketIo::socket(self)
    }
}

/// Opens a WebSocket to a `ws://` or `wss://` URL (`http://` and `https://` are accepted too)
/// through `client`, which resolves, connects, tunnels through a proxy, runs TLS and honours
/// `cancel` and its timeouts while the handshake is in progress. After the `101` answer is
/// checked the connection belongs to the returned [`WebSocket`]; `cancel` is not kept.
///
/// A server that does not upgrade is `NetError::Status` with the status it answered.
pub fn connect(
    client: &Client,
    url: &str,
    options: &WsOptions,
    cancel: &CancelToken,
) -> NetResult<WebSocket> {
    let url = Url::parse(url)?;
    if !matches!(url.scheme(), "ws" | "wss" | "http" | "https") {
        return Err(NetError::Unsupported(format!(
            "a WebSocket cannot connect to a {}: URL",
            url.scheme()
        )));
    }
    let key = new_client_key()?;
    let mut request = Request::new("GET", url);
    request.headers = client_handshake_headers(&key, options);
    request.redirect = Redirect::Manual;
    request.total_timeout = Some(options.handshake_timeout);
    let response = client.send(request, cancel)?;
    if response.status != 101 {
        return Err(NetError::Status {
            status: response.status,
            status_text: response.status_text,
        });
    }
    let protocol = check_handshake_response(&response.headers, &key, &options.protocols)?;
    let upgraded = response.into_upgraded()?;
    WebSocket::from_transport(upgraded, Role::Client, &[], protocol, options)
}

/// Checks the `101` answer of a server against the key that was sent; returns the sub-protocol
/// the server selected.
pub fn check_handshake_response(
    headers: &Headers,
    key: &str,
    offered: &[String],
) -> NetResult<Option<String>> {
    let bad = |text: &str| NetError::Protocol(format!("WebSocket handshake failed: {text}"));
    if !headers.has_token("upgrade", "websocket") {
        return Err(bad("the server did not answer Upgrade: websocket"));
    }
    if !headers.has_token("connection", "upgrade") {
        return Err(bad("the server did not answer Connection: Upgrade"));
    }
    if headers.get("sec-websocket-accept").map(str::trim) != Some(accept_key(key).as_str()) {
        return Err(bad("Sec-WebSocket-Accept does not match the key"));
    }
    if headers
        .get("sec-websocket-extensions")
        .is_some_and(|value| !value.trim().is_empty())
    {
        return Err(bad("the server selected an extension that was not offered"));
    }
    match headers.get("sec-websocket-protocol").map(str::trim) {
        None | Some("") => Ok(None),
        Some(chosen) if offered.iter().any(|ours| ours == chosen) => Ok(Some(chosen.to_string())),
        Some(chosen) => Err(bad(&format!(
            "the server selected the sub-protocol {chosen:?}, which was not offered"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_all(role: Role, bytes: &[u8]) -> Vec<Frame> {
        let mut decoder = FrameDecoder::new(role, 1 << 20);
        decoder.push(bytes);
        let mut frames = Vec::new();
        while let Some(frame) = decoder.next_frame().expect("valid frames") {
            frames.push(frame);
        }
        assert_eq!(decoder.buffered(), 0);
        frames
    }

    #[test]
    fn accept_key_matches_the_rfc_6455_example() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        assert_eq!(
            accept_key(" dGhlIHNhbXBsZSBub25jZQ== "),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn client_keys_are_16_random_bytes_in_base64() {
        let first = new_client_key().expect("random");
        let second = new_client_key().expect("random");
        assert_eq!(first.len(), 24);
        assert!(first.ends_with("=="));
        assert_ne!(first, second);
    }

    #[test]
    fn rfc_unmasked_text_frame() {
        let wire = [0x81, 0x05, 0x48, 0x65, 0x6c, 0x6c, 0x6f];
        let frames = decode_all(Role::Client, &wire);
        assert_eq!(
            frames,
            vec![Frame {
                fin: true,
                opcode: Opcode::Text,
                payload: b"Hello".to_vec()
            }]
        );
        let mut out = Vec::new();
        encode_frame(&mut out, true, Opcode::Text, b"Hello", None);
        assert_eq!(out, wire);
    }

    #[test]
    fn rfc_masked_text_frame() {
        let wire = [
            0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
        ];
        let frames = decode_all(Role::Server, &wire);
        assert_eq!(frames[0].payload, b"Hello");
        let mut out = Vec::new();
        encode_frame(
            &mut out,
            true,
            Opcode::Text,
            b"Hello",
            Some([0x37, 0xfa, 0x21, 0x3d]),
        );
        assert_eq!(out, wire);
    }

    #[test]
    fn rfc_fragmented_message_with_a_ping_in_the_middle() {
        let wire = [
            0x01, 0x03, 0x48, 0x65, 0x6c, // "Hel", FIN clear
            0x89, 0x00, // ping between the fragments
            0x80, 0x02, 0x6c, 0x6f, // "lo", continuation with FIN
        ];
        let frames = decode_all(Role::Client, &wire);
        assert_eq!(frames.len(), 3);
        assert!(!frames[0].fin);
        assert_eq!(frames[2].opcode, Opcode::Continuation);
        let mut assembler = Assembler::new(1024);
        let mut messages = Vec::new();
        for frame in frames {
            if let Some(message) = assembler.push(frame).expect("valid") {
                messages.push(message);
            }
        }
        assert_eq!(
            messages,
            vec![Message::Ping(Vec::new()), Message::Text("Hello".into())]
        );
    }

    #[test]
    fn rfc_ping_and_masked_pong() {
        let ping = [0x89, 0x05, 0x48, 0x65, 0x6c, 0x6c, 0x6f];
        let frames = decode_all(Role::Client, &ping);
        assert_eq!(frames[0].opcode, Opcode::Ping);
        assert_eq!(frames[0].payload, b"Hello");
        let pong = [
            0x8a, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
        ];
        let mut out = Vec::new();
        encode_frame(
            &mut out,
            true,
            Opcode::Pong,
            b"Hello",
            Some([0x37, 0xfa, 0x21, 0x3d]),
        );
        assert_eq!(out, pong);
        assert_eq!(decode_all(Role::Server, &pong)[0].opcode, Opcode::Pong);
    }

    #[test]
    fn the_126_length_form_carries_256_bytes() {
        let payload = vec![0xAB; 256];
        let mut out = Vec::new();
        encode_frame(&mut out, true, Opcode::Binary, &payload, None);
        assert_eq!(&out[..4], &[0x82, 0x7e, 0x01, 0x00]);
        assert_eq!(out.len(), 4 + 256);
        assert_eq!(decode_all(Role::Client, &out)[0].payload, payload);
    }

    #[test]
    fn the_127_length_form_carries_64_kib() {
        let payload: Vec<u8> = (0..65536u32).map(|n| (n % 251) as u8).collect();
        let mut out = Vec::new();
        encode_frame(&mut out, true, Opcode::Binary, &payload, None);
        assert_eq!(&out[..10], &[0x82, 0x7f, 0, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(decode_all(Role::Client, &out)[0].payload, payload);
        let mut masked = Vec::new();
        encode_frame(
            &mut masked,
            true,
            Opcode::Binary,
            &payload,
            Some([1, 2, 3, 4]),
        );
        assert_eq!(decode_all(Role::Server, &masked)[0].payload, payload);
    }

    #[test]
    fn length_forms_switch_at_126_and_65536() {
        for (len, header) in [(125usize, 2usize), (126, 4), (65535, 4), (65536, 10)] {
            let mut out = Vec::new();
            encode_frame(&mut out, true, Opcode::Binary, &vec![7u8; len], None);
            assert_eq!(out.len(), header + len, "length {len}");
        }
    }

    #[test]
    fn frames_split_at_every_byte_still_decode() {
        let mut wire = Vec::new();
        encode_frame(
            &mut wire,
            false,
            Opcode::Text,
            b"split ",
            Some([9, 8, 7, 6]),
        );
        encode_frame(
            &mut wire,
            true,
            Opcode::Continuation,
            &vec![b'x'; 300],
            Some([1, 2, 3, 4]),
        );
        let mut decoder = FrameDecoder::new(Role::Server, 1 << 20);
        let mut frames = Vec::new();
        for byte in &wire {
            decoder.push(std::slice::from_ref(byte));
            while let Some(frame) = decoder.next_frame().expect("valid") {
                frames.push(frame);
            }
        }
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].payload, b"split ");
        assert_eq!(frames[1].payload.len(), 300);
    }

    #[test]
    fn header_rules_are_enforced_before_the_payload_arrives() {
        let check = |role: Role, bytes: &[u8]| {
            let mut decoder = FrameDecoder::new(role, 1000);
            decoder.push(bytes);
            decoder.next_frame().expect_err("must be rejected")
        };
        assert_eq!(check(Role::Client, &[0xC1, 0x00]), FrameError::ReservedBits);
        assert_eq!(
            check(Role::Client, &[0x83, 0x00]),
            FrameError::UnknownOpcode(3)
        );
        assert_eq!(
            check(Role::Client, &[0x09, 0x00]),
            FrameError::FragmentedControl
        );
        assert_eq!(
            check(Role::Client, &[0x89, 0x7e, 0x00, 0x7e]),
            FrameError::ControlTooLong
        );
        assert_eq!(
            check(Role::Client, &[0x81, 0x80]),
            FrameError::MaskedServerFrame
        );
        assert_eq!(
            check(Role::Server, &[0x81, 0x05]),
            FrameError::UnmaskedClientFrame
        );
        assert_eq!(
            check(Role::Client, &[0x82, 0x7e, 0x00, 0x05]),
            FrameError::BadLength
        );
        assert_eq!(
            check(Role::Client, &[0x82, 0x7f, 0, 0, 0, 0, 0, 0, 0xff, 0xff]),
            FrameError::BadLength
        );
        assert_eq!(
            check(Role::Client, &[0x82, 0x7f, 0x80, 0, 0, 0, 0, 1, 0, 0]),
            FrameError::BadLength
        );
        assert_eq!(
            check(Role::Client, &[0x82, 0x7e, 0x10, 0x00]),
            FrameError::TooLarge {
                size: 4096,
                limit: 1000
            }
        );
        assert_eq!(
            FrameError::TooLarge { size: 1, limit: 0 }.close_code(),
            1009
        );
        assert_eq!(FrameError::ReservedBits.close_code(), 1002);
    }

    #[test]
    fn partial_headers_wait_for_more_bytes() {
        let mut decoder = FrameDecoder::new(Role::Server, 1000);
        for chunk in [&[0x81][..], &[0xfe][..], &[0x00][..]] {
            decoder.push(chunk);
            assert_eq!(decoder.next_frame(), Ok(None));
        }
    }

    #[test]
    fn assembler_rejects_broken_message_sequences() {
        let data = |fin: bool, opcode: Opcode, bytes: &[u8]| Frame {
            fin,
            opcode,
            payload: bytes.to_vec(),
        };
        let mut assembler = Assembler::new(10);
        assert_eq!(
            assembler.push(data(true, Opcode::Continuation, b"x")),
            Err(FrameError::UnexpectedContinuation)
        );
        assert_eq!(assembler.push(data(false, Opcode::Text, b"ab")), Ok(None));
        assert_eq!(
            assembler.push(data(true, Opcode::Binary, b"x")),
            Err(FrameError::InterleavedMessage)
        );
        let mut assembler = Assembler::new(10);
        assert_eq!(
            assembler.push(data(false, Opcode::Binary, b"123456")),
            Ok(None)
        );
        assert_eq!(
            assembler.push(data(true, Opcode::Continuation, b"789012")),
            Err(FrameError::TooLarge {
                size: 12,
                limit: 10
            })
        );
        let mut assembler = Assembler::new(10);
        assert_eq!(
            assembler.push(data(true, Opcode::Text, &[0xff, 0xfe])),
            Err(FrameError::InvalidUtf8)
        );
        assert_eq!(FrameError::InvalidUtf8.close_code(), 1007);
        assert_eq!(
            assembler.push(data(true, Opcode::Binary, &[0xff, 0xfe])),
            Ok(Some(Message::Binary(vec![0xff, 0xfe])))
        );
    }

    #[test]
    fn utf8_split_across_fragments_is_validated_on_the_whole_message() {
        let bytes = "h\u{e9}llo".as_bytes();
        let mut assembler = Assembler::new(100);
        let first = Frame {
            fin: false,
            opcode: Opcode::Text,
            payload: bytes[..2].to_vec(),
        };
        let last = Frame {
            fin: true,
            opcode: Opcode::Continuation,
            payload: bytes[2..].to_vec(),
        };
        assert_eq!(assembler.push(first), Ok(None));
        assert_eq!(
            assembler.push(last),
            Ok(Some(Message::Text("h\u{e9}llo".into())))
        );
    }

    #[test]
    fn close_frames_carry_a_validated_status_and_reason() {
        let payload = close_payload(1000, "bye");
        assert_eq!(payload, [0x03, 0xe8, b'b', b'y', b'e']);
        let frame = Frame {
            fin: true,
            opcode: Opcode::Close,
            payload,
        };
        let mut assembler = Assembler::new(100);
        assert_eq!(
            assembler.push(frame),
            Ok(Some(Message::Close(Some(CloseFrame {
                code: 1000,
                reason: "bye".into()
            }))))
        );
        let empty = Frame {
            fin: true,
            opcode: Opcode::Close,
            payload: Vec::new(),
        };
        assert_eq!(assembler.push(empty), Ok(Some(Message::Close(None))));
        let one = Frame {
            fin: true,
            opcode: Opcode::Close,
            payload: vec![3],
        };
        assert_eq!(assembler.push(one), Err(FrameError::BadClose));
        let bad_utf8 = Frame {
            fin: true,
            opcode: Opcode::Close,
            payload: vec![0x03, 0xe8, 0xff],
        };
        assert_eq!(assembler.push(bad_utf8), Err(FrameError::InvalidUtf8));
        for code in [0u16, 999, 1004, 1005, 1006, 1015, 1016, 2999, 5000] {
            let frame = Frame {
                fin: true,
                opcode: Opcode::Close,
                payload: code.to_be_bytes().to_vec(),
            };
            assert_eq!(
                assembler.push(frame),
                Err(FrameError::BadClose),
                "code {code}"
            );
        }
        for code in [
            1000u16, 1001, 1002, 1003, 1007, 1008, 1009, 1010, 1011, 1012, 1013, 1014, 3000, 4999,
        ] {
            assert!(is_valid_close_code(code), "code {code}");
        }
    }

    #[test]
    fn close_reasons_are_cut_on_a_char_boundary_within_123_bytes() {
        let reason = "\u{e9}".repeat(100);
        let payload = close_payload(1001, &reason);
        assert!(payload.len() <= 125);
        assert!(std::str::from_utf8(&payload[2..]).is_ok());
        assert_eq!(payload.len(), 2 + 122);
    }

    // ---- handshake pieces ----

    #[test]
    fn handshake_request_headers_define_the_upgrade_and_cannot_be_overridden() {
        let mut extra = Headers::new();
        extra.append("Authorization", "Bearer t");
        extra.append("Upgrade", "evil");
        extra.append("sec-websocket-key", "evil");
        extra.append("Host", "evil.test");
        let options = WsOptions {
            protocols: vec!["a".into(), "b".into()],
            origin: Some("https://app.test".into()),
            headers: extra,
            ..WsOptions::default()
        };
        let headers = client_handshake_headers("KEY", &options);
        assert_eq!(headers.get("upgrade"), Some("websocket"));
        assert_eq!(headers.get("connection"), Some("Upgrade"));
        assert_eq!(headers.get("sec-websocket-key"), Some("KEY"));
        assert_eq!(headers.get("sec-websocket-version"), Some("13"));
        assert_eq!(headers.get("sec-websocket-protocol"), Some("a, b"));
        assert_eq!(headers.get("origin"), Some("https://app.test"));
        assert_eq!(headers.get("authorization"), Some("Bearer t"));
        assert!(!headers.contains("host"));
        assert_eq!(headers.get_all("upgrade").count(), 1);
    }

    fn server_answer(key: &str, extra: &[(&str, &str)]) -> Headers {
        let mut headers =
            Headers::from_pairs([("Upgrade", "websocket"), ("Connection", "Upgrade")]);
        headers.append("Sec-WebSocket-Accept", accept_key(key));
        for (name, value) in extra {
            headers.append(*name, *value);
        }
        headers
    }

    #[test]
    fn the_server_answer_is_checked_against_the_key_and_the_offer() {
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let offered = vec!["chat".to_string()];
        assert_eq!(
            check_handshake_response(&server_answer(key, &[]), key, &offered).expect("ok"),
            None
        );
        let chosen = server_answer(key, &[("Sec-WebSocket-Protocol", "chat")]);
        assert_eq!(
            check_handshake_response(&chosen, key, &offered)
                .expect("ok")
                .as_deref(),
            Some("chat")
        );
        let wrong_protocol = server_answer(key, &[("Sec-WebSocket-Protocol", "other")]);
        assert!(check_handshake_response(&wrong_protocol, key, &offered).is_err());
        let extension = server_answer(key, &[("Sec-WebSocket-Extensions", "permessage-deflate")]);
        assert!(check_handshake_response(&extension, key, &offered).is_err());
        assert!(check_handshake_response(&server_answer("another", &[]), key, &offered).is_err());
        let mut no_upgrade = Headers::new();
        no_upgrade.append("Sec-WebSocket-Accept", accept_key(key));
        assert!(check_handshake_response(&no_upgrade, key, &offered).is_err());
        let mut no_connection = Headers::from_pairs([("Upgrade", "websocket")]);
        no_connection.append("Sec-WebSocket-Accept", accept_key(key));
        assert!(check_handshake_response(&no_connection, key, &offered).is_err());
    }

    #[test]
    fn keys_must_be_16_bytes_of_base64() {
        assert!(is_valid_key("dGhlIHNhbXBsZSBub25jZQ=="));
        assert!(is_valid_key(&new_client_key().expect("random")));
        for bad in [
            "",
            "short==",
            "dGhlIHNhbXBsZSBub25jZQ=",
            "dGhlIHNhbXBsZSBub25jZQ!!",
            "dGhlIHNhbXBsZSBub25jZR==",
        ] {
            assert!(!is_valid_key(bad), "{bad:?}");
        }
    }

    // ---- connections over loopback ----

    use crate::server::Server;
    use std::net::SocketAddr;
    use std::sync::Arc;
    use zc_rt::CancelReason;

    struct WsServer {
        addr: SocketAddr,
        cancel: CancelToken,
        thread: Option<thread::JoinHandle<NetResult<()>>>,
    }

    impl WsServer {
        fn start<F>(options: WsOptions, session: F) -> WsServer
        where
            F: Fn(WebSocket, &CancelToken) -> NetResult<()> + Send + Sync + 'static,
        {
            let server = Server::bind("127.0.0.1:0").expect("bind");
            let addr = server.local_addr();
            let cancel = CancelToken::new();
            let token = cancel.clone();
            let thread = thread::spawn(move || {
                server.serve(
                    move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                        let socket = accept(request, response, &options)?;
                        session(socket, request.cancel())
                    },
                    &token,
                )
            });
            WsServer {
                addr,
                cancel,
                thread: Some(thread),
            }
        }
    }

    impl Drop for WsServer {
        fn drop(&mut self) {
            self.cancel.cancel(CancelReason::Shutdown);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn echo(socket: WebSocket, cancel: &CancelToken) -> NetResult<()> {
        loop {
            match socket.recv(cancel)? {
                Message::Text(text) => socket.send_text(&text)?,
                Message::Binary(data) => socket.send_binary(&data)?,
                Message::Close(_) => return Ok(()),
                Message::Ping(_) | Message::Pong(_) => {}
            }
        }
    }

    /// Reads up to the end of an HTTP head; the bytes after it are returned separately.
    fn read_http_head(stream: &mut TcpStream) -> (String, Vec<u8>) {
        let mut data = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let rest = data.split_off(at + 4);
                return (String::from_utf8(data).expect("utf-8 head"), rest);
            }
            let count = stream.read(&mut chunk).expect("read head");
            assert!(count > 0, "the server closed during the head");
            data.extend_from_slice(&chunk[..count]);
        }
    }

    fn head_headers(head: &str) -> Headers {
        let mut headers = Headers::new();
        for line in head.split("\r\n").skip(1).filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':').expect("header line");
            headers.append(name, value.trim());
        }
        headers
    }

    fn open_raw(addr: SocketAddr) -> TcpStream {
        let stream = TcpStream::connect(addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        stream
    }

    fn upgrade_text(addr: SocketAddr, key: &str, extra: &str) -> String {
        format!(
            "GET /ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n{extra}\r\n"
        )
    }

    /// The client side of the handshake on a raw socket, then a [`WebSocket`] on it.
    fn connect_raw(addr: SocketAddr, options: &WsOptions) -> NetResult<WebSocket> {
        let mut stream = open_raw(addr);
        let key = new_client_key()?;
        let mut request = format!("GET /ws HTTP/1.1\r\nHost: {addr}\r\n");
        for (name, value) in client_handshake_headers(&key, options).iter() {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes())?;
        let (head, leftover) = read_http_head(&mut stream);
        assert!(head.starts_with("HTTP/1.1 101 "), "{head}");
        let protocol = check_handshake_response(&head_headers(&head), &key, &options.protocols)?;
        WebSocket::from_transport(stream, Role::Client, &leftover, protocol, options)
    }

    fn read_frame(stream: &mut TcpStream, decoder: &mut FrameDecoder) -> Option<Frame> {
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(frame) = decoder.next_frame().expect("a valid frame") {
                return Some(frame);
            }
            let count = stream.read(&mut chunk).unwrap_or(0);
            if count == 0 {
                return None;
            }
            decoder.push(&chunk[..count]);
        }
    }

    fn masked(fin: bool, opcode: Opcode, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_frame(
            &mut out,
            fin,
            opcode,
            payload,
            Some([0x11, 0x22, 0x33, 0x44]),
        );
        out
    }

    fn never() -> CancelToken {
        CancelToken::new()
    }

    #[test]
    fn a_client_and_a_server_exchange_text_binary_ping_and_a_clean_close() {
        let server = WsServer::start(WsOptions::default(), echo);
        let client = connect_raw(server.addr, &WsOptions::default()).expect("connect");
        client.send_text("hello").expect("send");
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Text("hello".into())
        );
        client.send_text("").expect("empty");
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Text(String::new())
        );
        client.send_text("h\u{e9}llo \u{1f980}").expect("send");
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Text("h\u{e9}llo \u{1f980}".into())
        );
        client.send_binary(&[0, 1, 2, 255]).expect("send");
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Binary(vec![0, 1, 2, 255])
        );
        let big: Vec<u8> = (0..300_000u32).map(|n| (n % 253) as u8).collect();
        client.send_binary(&big).expect("send big");
        assert_eq!(client.recv(&never()).expect("echo"), Message::Binary(big));
        client.send_ping(b"are you there").expect("ping");
        client.send_text("after the ping").expect("send");
        assert_eq!(
            client.recv(&never()).expect("pong"),
            Message::Pong(b"are you there".to_vec())
        );
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Text("after the ping".into())
        );
        client.close(1000, "done").expect("close");
        assert!(client.is_closed());
        assert!(client.send_text("late").is_err());
        assert!(client.recv(&never()).is_err());
    }

    #[test]
    fn the_server_selects_the_first_offered_sub_protocol_it_supports() {
        let options = WsOptions {
            protocols: vec!["alpha".into(), "gamma".into()],
            ..WsOptions::default()
        };
        let server = WsServer::start(options, echo);
        let offer = WsOptions {
            protocols: vec!["beta".into(), "gamma".into(), "alpha".into()],
            ..WsOptions::default()
        };
        let client = connect_raw(server.addr, &offer).expect("connect");
        assert_eq!(client.protocol(), Some("gamma"));
        let none = WsOptions {
            protocols: vec!["zeta".into()],
            ..WsOptions::default()
        };
        let client = connect_raw(server.addr, &none).expect("connect");
        assert_eq!(client.protocol(), None);
    }

    #[test]
    fn invalid_upgrade_requests_are_refused_with_the_right_status() {
        let options = WsOptions {
            allowed_origins: Some(vec!["https://ok.test".into()]),
            ..WsOptions::default()
        };
        let server = WsServer::start(options, echo);
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let cases: Vec<(String, u16)> = vec![
            (
                "GET /ws HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n".to_string(),
                400,
            ),
            (
                upgrade_text(server.addr, key, "Origin: https://evil.test\r\n"),
                403,
            ),
            (
                upgrade_text(server.addr, "short", "Origin: https://ok.test\r\n"),
                400,
            ),
            (
                upgrade_text(server.addr, key, "Origin: https://ok.test\r\n")
                    .replace("Version: 13", "Version: 8"),
                426,
            ),
            (
                upgrade_text(server.addr, key, "").replace("GET", "POST"),
                405,
            ),
        ];
        for (request, status) in cases {
            let mut stream = open_raw(server.addr);
            stream.write_all(request.as_bytes()).expect("send");
            let (head, _) = read_http_head(&mut stream);
            assert!(head.starts_with(&format!("HTTP/1.1 {status} ")), "{head}");
            if status == 426 {
                assert_eq!(head_headers(&head).get("sec-websocket-version"), Some("13"));
            }
        }
        let mut stream = open_raw(server.addr);
        stream
            .write_all(upgrade_text(server.addr, key, "Origin: https://ok.test\r\n").as_bytes())
            .expect("send");
        let (head, _) = read_http_head(&mut stream);
        assert!(head.starts_with("HTTP/1.1 101 "), "{head}");
        let accept = head_headers(&head);
        assert_eq!(
            accept.get("sec-websocket-accept"),
            Some("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")
        );
        let mut no_origin = open_raw(server.addr);
        no_origin
            .write_all(upgrade_text(server.addr, key, "").as_bytes())
            .expect("send");
        assert!(
            read_http_head(&mut no_origin)
                .0
                .starts_with("HTTP/1.1 101 ")
        );
    }

    #[test]
    fn frames_that_arrive_with_the_handshake_are_not_lost() {
        let server = WsServer::start(WsOptions::default(), echo);
        let mut stream = open_raw(server.addr);
        let mut request = upgrade_text(server.addr, "dGhlIHNhbXBsZSBub25jZQ==", "").into_bytes();
        request.extend(masked(true, Opcode::Text, b"early"));
        stream.write_all(&request).expect("send");
        let (head, leftover) = read_http_head(&mut stream);
        assert!(head.starts_with("HTTP/1.1 101 "));
        let mut decoder = FrameDecoder::new(Role::Client, 1 << 20);
        decoder.push(&leftover);
        let frame = read_frame(&mut stream, &mut decoder).expect("echo of the early frame");
        assert_eq!(frame.payload, b"early");
    }

    #[test]
    fn fragmented_messages_with_interleaved_pings_are_reassembled() {
        let server = WsServer::start(WsOptions::default(), echo);
        let mut stream = open_raw(server.addr);
        stream
            .write_all(upgrade_text(server.addr, "dGhlIHNhbXBsZSBub25jZQ==", "").as_bytes())
            .expect("send");
        let (_, leftover) = read_http_head(&mut stream);
        let mut decoder = FrameDecoder::new(Role::Client, 1 << 20);
        decoder.push(&leftover);
        let mut wire = masked(false, Opcode::Text, b"Hel");
        wire.extend(masked(true, Opcode::Ping, b"mid"));
        wire.extend(masked(false, Opcode::Continuation, b"lo, "));
        wire.extend(masked(true, Opcode::Continuation, b"world"));
        for piece in wire.chunks(5) {
            stream.write_all(piece).expect("send piece");
        }
        let pong = read_frame(&mut stream, &mut decoder).expect("pong");
        assert_eq!(
            (pong.opcode, pong.payload.as_slice()),
            (Opcode::Pong, &b"mid"[..])
        );
        let echoed = read_frame(&mut stream, &mut decoder).expect("echo");
        assert_eq!(
            (echoed.opcode, echoed.payload.as_slice()),
            (Opcode::Text, &b"Hello, world"[..])
        );
        stream
            .write_all(&masked(true, Opcode::Close, &close_payload(1000, "")))
            .expect("close");
        let close = read_frame(&mut stream, &mut decoder).expect("close echo");
        assert_eq!(
            (close.opcode, close.payload),
            (Opcode::Close, 1000u16.to_be_bytes().to_vec())
        );
    }

    fn violation(wire: &[u8], options: WsOptions) -> u16 {
        let server = WsServer::start(options, echo);
        let mut stream = open_raw(server.addr);
        stream
            .write_all(upgrade_text(server.addr, "dGhlIHNhbXBsZSBub25jZQ==", "").as_bytes())
            .expect("send");
        let (_, leftover) = read_http_head(&mut stream);
        let mut decoder = FrameDecoder::new(Role::Client, 1 << 20);
        decoder.push(&leftover);
        stream.write_all(wire).expect("violation");
        let close = read_frame(&mut stream, &mut decoder).expect("a close frame");
        assert_eq!(close.opcode, Opcode::Close);
        u16::from_be_bytes([close.payload[0], close.payload[1]])
    }

    #[test]
    fn protocol_violations_are_answered_with_the_matching_close_code() {
        let defaults = WsOptions::default;
        let mut unmasked = Vec::new();
        encode_frame(&mut unmasked, true, Opcode::Text, b"x", None);
        assert_eq!(violation(&unmasked, defaults()), 1002);
        assert_eq!(
            violation(&masked(true, Opcode::Text, &[0xff, 0xfe, 0xfd]), defaults()),
            1007
        );
        assert_eq!(
            violation(&masked(true, Opcode::Continuation, b"x"), defaults()),
            1002
        );
        let mut reserved = masked(true, Opcode::Text, b"x");
        reserved[0] |= 0x40;
        assert_eq!(violation(&reserved, defaults()), 1002);
        let small = WsOptions {
            max_message_bytes: 16,
            ..WsOptions::default()
        };
        assert_eq!(
            violation(&masked(true, Opcode::Binary, &[0u8; 17]), small),
            1009
        );
        let mut fragments = masked(false, Opcode::Binary, &[0u8; 10]);
        fragments.extend(masked(true, Opcode::Continuation, &[0u8; 10]));
        let small = WsOptions {
            max_message_bytes: 16,
            ..WsOptions::default()
        };
        assert_eq!(violation(&fragments, small), 1009);
    }

    #[test]
    fn a_blocked_recv_is_cancelled_within_200_ms_and_the_socket_stays_usable() {
        let server = WsServer::start(WsOptions::default(), echo);
        let client = Arc::new(connect_raw(server.addr, &WsOptions::default()).expect("connect"));
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = client.recv(&token).expect_err("cancelled");
        let waited = started.elapsed();
        canceller.join().expect("canceller");
        assert!(err.is_cancelled(), "{err}");
        assert!(
            waited < Duration::from_millis(200),
            "returned after {waited:?}"
        );
        let already = CancelToken::new();
        already.cancel(CancelReason::Shutdown);
        let started = Instant::now();
        assert!(client.recv(&already).expect_err("cancelled").is_cancelled());
        assert!(started.elapsed() < Duration::from_millis(50));
        client.send_text("still works").expect("send");
        assert_eq!(
            client.recv(&never()).expect("echo"),
            Message::Text("still works".into())
        );
    }

    #[test]
    fn one_thread_may_send_while_another_waits_in_recv() {
        let server = WsServer::start(WsOptions::default(), echo);
        let client = Arc::new(connect_raw(server.addr, &WsOptions::default()).expect("connect"));
        let reader = Arc::clone(&client);
        let receiving = thread::spawn(move || {
            let token = CancelToken::new();
            let mut texts = Vec::new();
            while texts.len() < 50 {
                match reader.recv(&token).expect("message") {
                    Message::Text(text) => texts.push(text),
                    other => panic!("unexpected {other:?}"),
                }
            }
            texts
        });
        let started = Instant::now();
        for n in 0..50 {
            client.send_text(&format!("m{n}")).expect("send");
        }
        let texts = receiving.join().expect("reader thread");
        assert_eq!(texts, (0..50).map(|n| format!("m{n}")).collect::<Vec<_>>());
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "50 round trips took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_peer_that_vanishes_ends_recv_and_abort_unblocks_it() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let accepting = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let (head, _) = read_http_head(&mut stream);
            let key = head_headers(&head)
                .get("sec-websocket-key")
                .expect("key")
                .to_string();
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n",
                accept_key(&key)
            );
            stream.write_all(answer.as_bytes()).expect("answer");
            stream
        });
        let client = Arc::new(connect_raw(addr, &WsOptions::default()).expect("connect"));
        let peer = accepting.join().expect("accept thread");
        let waiting = Arc::clone(&client);
        let blocked = thread::spawn(move || waiting.recv(&CancelToken::new()));
        thread::sleep(Duration::from_millis(30));
        let started = Instant::now();
        client.abort();
        let err = blocked.join().expect("recv thread").expect_err("aborted");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        assert!(!err.is_cancelled(), "{err}");
        assert!(client.is_closed());
        drop(peer);
        let second = connect_dropping_peer();
        let err = second.recv(&never()).expect_err("eof");
        assert_eq!(err.code(), "UND_ERR_SOCKET", "{err}");
    }

    /// A client whose peer closes the TCP connection right after the handshake.
    fn connect_dropping_peer() -> WebSocket {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let peer = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let (head, _) = read_http_head(&mut stream);
            let key = head_headers(&head)
                .get("sec-websocket-key")
                .expect("key")
                .to_string();
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n",
                accept_key(&key)
            );
            stream.write_all(answer.as_bytes()).expect("answer");
        });
        let client = connect_raw(addr, &WsOptions::default()).expect("connect");
        peer.join().expect("peer thread");
        client
    }

    #[test]
    fn the_server_can_close_first_and_both_sides_see_the_code() {
        let server = WsServer::start(
            WsOptions::default(),
            |socket: WebSocket, cancel: &CancelToken| {
                assert_eq!(socket.recv(cancel)?, Message::Text("go".into()));
                socket.close(4001, "server says bye")
            },
        );
        let client = connect_raw(server.addr, &WsOptions::default()).expect("connect");
        client.send_text("go").expect("send");
        let message = client.recv(&never()).expect("close frame");
        assert_eq!(
            message,
            Message::Close(Some(CloseFrame {
                code: 4001,
                reason: "server says bye".into()
            }))
        );
        assert!(client.recv(&never()).is_err());
    }

    #[test]
    fn close_rejects_codes_that_cannot_go_on_the_wire() {
        let server = WsServer::start(WsOptions::default(), echo);
        let client = connect_raw(server.addr, &WsOptions::default()).expect("connect");
        for code in [0u16, 999, 1005, 1006, 1015, 2000, 5000] {
            assert!(
                matches!(client.close(code, ""), Err(NetError::Protocol(_))),
                "{code}"
            );
        }
        assert!(!client.is_closed());
        client.close(1001, "").expect("going away is fine");
    }

    #[test]
    fn a_silent_peer_is_waited_for_only_up_to_the_close_timeout() {
        let server = WsServer::start(
            WsOptions::default(),
            |socket: WebSocket, cancel: &CancelToken| {
                let _ = cancel.wait(Duration::from_secs(5));
                drop(socket);
                Ok(())
            },
        );
        let options = WsOptions {
            close_timeout: Duration::from_millis(80),
            ..WsOptions::default()
        };
        let client = connect_raw(server.addr, &options).expect("connect");
        let started = Instant::now();
        client.close(1000, "").expect("close");
        let waited = started.elapsed();
        assert!(
            waited >= Duration::from_millis(60) && waited < Duration::from_millis(400),
            "{waited:?}"
        );
        assert!(client.is_closed());
    }

    // ---- through the client ----

    use crate::client::ClientOptions;
    use crate::server::testing::Origin;
    use std::sync::Mutex as StdMutex;

    fn http_client() -> Client {
        Client::new(ClientOptions::default())
    }

    #[test]
    fn connect_opens_a_websocket_through_the_client_and_negotiates_a_sub_protocol() {
        let server = WsServer::start(
            WsOptions {
                protocols: vec!["v2".into()],
                ..WsOptions::default()
            },
            echo,
        );
        let options = WsOptions {
            protocols: vec!["v1".into(), "v2".into()],
            origin: Some("https://app.test".into()),
            ..WsOptions::default()
        };
        let url = format!("ws://{}/ws", server.addr);
        let socket = connect(&http_client(), &url, &options, &never()).expect("connect");
        assert_eq!(socket.protocol(), Some("v2"));
        socket.send_text("via the client").expect("send");
        assert_eq!(
            socket.recv(&never()).expect("echo"),
            Message::Text("via the client".into())
        );
        socket.send_binary(&[7u8; 70_000]).expect("send");
        assert_eq!(
            socket.recv(&never()).expect("echo"),
            Message::Binary(vec![7u8; 70_000])
        );
        socket.close(1000, "").expect("close");
        let http_url = format!("http://{}/ws", server.addr);
        let socket =
            connect(&http_client(), &http_url, &WsOptions::default(), &never()).expect("http URL");
        assert_eq!(socket.protocol(), None);
    }

    #[test]
    fn connect_sends_the_extra_headers_and_the_origin() {
        let seen: Arc<StdMutex<Vec<(String, String)>>> = Arc::new(StdMutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let origin = Origin::start(
            move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                let mut seen = log.lock().expect("log");
                for name in [
                    "authorization",
                    "origin",
                    "x-trace",
                    "sec-websocket-version",
                ] {
                    seen.push((
                        name.to_string(),
                        request.header(name).unwrap_or("-").to_string(),
                    ));
                }
                drop(seen);
                let socket = accept(request, response, &WsOptions::default())?;
                socket.close(1000, "")
            },
        );
        let mut extra = Headers::new();
        extra.append("Authorization", "Bearer t");
        extra.append("X-Trace", "abc");
        let options = WsOptions {
            headers: extra,
            origin: Some("https://app.test".into()),
            ..WsOptions::default()
        };
        let socket = connect(
            &http_client(),
            &format!("ws://{}/", origin.addr),
            &options,
            &never(),
        )
        .expect("connect");
        let _ = socket.recv(&never());
        let seen = seen.lock().expect("log").clone();
        assert_eq!(
            seen,
            [
                ("authorization".to_string(), "Bearer t".to_string()),
                ("origin".to_string(), "https://app.test".to_string()),
                ("x-trace".to_string(), "abc".to_string()),
                ("sec-websocket-version".to_string(), "13".to_string()),
            ]
        );
    }

    #[test]
    fn connect_rejects_other_schemes_and_servers_that_do_not_upgrade() {
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.status(401).send_text("no")
            },
        );
        let client = http_client();
        let err = connect(
            &client,
            &format!("ws://{}/", origin.addr),
            &WsOptions::default(),
            &never(),
        )
        .expect_err("401");
        assert!(matches!(err, NetError::Status { status: 401, .. }), "{err}");
        for url in ["ftp://example.com/", "file:///x", "wss"] {
            let err = connect(&client, url, &WsOptions::default(), &never()).expect_err("scheme");
            assert!(
                matches!(err, NetError::Unsupported(_) | NetError::InvalidUrl(_)),
                "{url}: {err}"
            );
        }
    }

    /// A server that answers the upgrade request with `answer(key)` and then stays silent.
    fn scripted_upgrade(
        answer: impl Fn(&str) -> Vec<u8> + Send + 'static,
    ) -> (SocketAddr, thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let (head, _) = read_http_head(&mut stream);
            let key = head_headers(&head)
                .get("sec-websocket-key")
                .expect("key")
                .to_string();
            let reply = answer(&key);
            stream.write_all(&reply).expect("reply");
            let mut sink = [0u8; 64];
            while matches!(stream.read(&mut sink), Ok(count) if count > 0) {}
        });
        (addr, worker)
    }

    #[test]
    fn a_wrong_accept_key_or_a_missing_upgrade_fails_the_handshake() {
        let (addr, worker) = scripted_upgrade(|_| {
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: AAAAAAAAAAAAAAAAAAAAAAAAAAA=\r\n\r\n"
                .as_bytes()
                .to_vec()
        });
        let err = connect(
            &http_client(),
            &format!("ws://{addr}/"),
            &WsOptions::default(),
            &never(),
        )
        .expect_err("wrong key");
        assert!(
            matches!(&err, NetError::Protocol(text) if text.contains("Sec-WebSocket-Accept")),
            "{err}"
        );
        worker.join().expect("server thread");
        let (addr, worker) = scripted_upgrade(|key| {
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n",
                accept_key(key)
            )
            .into_bytes()
        });
        let err = connect(
            &http_client(),
            &format!("ws://{addr}/"),
            &WsOptions::default(),
            &never(),
        )
        .expect_err("no Upgrade field");
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        worker.join().expect("server thread");
    }

    #[test]
    fn frames_sent_together_with_the_101_answer_are_delivered() {
        let (addr, worker) = scripted_upgrade(|key| {
            let mut reply = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n",
                accept_key(key)
            )
            .into_bytes();
            encode_frame(&mut reply, true, Opcode::Text, b"welcome", None);
            reply
        });
        let socket = connect(
            &http_client(),
            &format!("ws://{addr}/"),
            &WsOptions::default(),
            &never(),
        )
        .expect("connect");
        assert_eq!(
            socket.recv(&never()).expect("early frame"),
            Message::Text("welcome".into())
        );
        socket.abort();
        worker.join().expect("server thread");
    }

    #[test]
    fn connect_is_cancelled_within_200_ms_while_the_server_stays_silent() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let cancel = CancelToken::new();
        let remote = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err = connect(
            &http_client(),
            &format!("ws://{addr}/"),
            &WsOptions::default(),
            &cancel,
        )
        .expect_err("cancelled");
        assert!(err.is_cancelled(), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        canceller.join().expect("canceller");
        drop(listener);
    }

    #[test]
    fn ping_payloads_are_limited_to_125_bytes() {
        let server = WsServer::start(WsOptions::default(), echo);
        let client = connect_raw(server.addr, &WsOptions::default()).expect("connect");
        assert!(client.send_ping(&[0u8; 126]).is_err());
        client.send_ping(&[0u8; 125]).expect("125 is fine");
        assert_eq!(
            client.recv(&never()).expect("pong"),
            Message::Pong(vec![0u8; 125])
        );
    }

    /// True when `text` holds `secret` as text or as the numbers of its bytes.
    fn holds(text: &str, secret: &str) -> bool {
        let numbers: Vec<String> = secret.bytes().map(|byte| byte.to_string()).collect();
        text.contains(secret) || text.contains(&numbers.join(", "))
    }

    #[test]
    fn the_debug_texts_hold_a_kind_and_a_length_and_no_payload() {
        let secret = "invented-payload-012";
        let bytes = || secret.as_bytes().to_vec();
        let close = || CloseFrame {
            code: 1000,
            reason: secret.to_string(),
        };
        let mut decoder = FrameDecoder::new(Role::Client, 1024);
        decoder.push(&[0x81, 40]);
        decoder.push(secret.as_bytes());
        let mut assembler = Assembler::new(1024);
        let first = Frame {
            fin: false,
            opcode: Opcode::Text,
            payload: bytes(),
        };
        assert!(assembler.push(first.clone()).expect("a fragment").is_none());
        let options = WsOptions {
            protocols: vec!["chat".to_string(), secret.to_string()],
            ..WsOptions::default()
        };
        let cases = [
            (
                "Frame",
                format!("{first:?}"),
                "Frame { fin: false, opcode: Text, payload: 20 bytes }",
            ),
            (
                "FrameDecoder",
                format!("{decoder:?}"),
                "FrameDecoder { role: Client, buf: 22 bytes, start: 0, max_payload: 1024 }",
            ),
            (
                "CloseFrame",
                format!("{:?}", close()),
                "CloseFrame { code: 1000, reason: 20 bytes }",
            ),
            (
                "Message::Text",
                format!("{:?}", Message::Text(secret.to_string())),
                "Text(20 bytes)",
            ),
            (
                "Message::Binary",
                format!("{:?}", Message::Binary(bytes())),
                "Binary(20 bytes)",
            ),
            (
                "Message::Ping",
                format!("{:?}", Message::Ping(bytes())),
                "Ping(20 bytes)",
            ),
            (
                "Message::Pong",
                format!("{:?}", Message::Pong(bytes())),
                "Pong(20 bytes)",
            ),
            (
                "Message::Close",
                format!("{:?}", Message::Close(Some(close()))),
                "Close(Some(CloseFrame { code: 1000, reason: 20 bytes }))",
            ),
            (
                "Assembler",
                format!("{assembler:?}"),
                "Assembler { max_message: 1024, partial: Some((true, 20 bytes)) }",
            ),
            (
                "WsOptions",
                format!("{options:?}"),
                "protocols: 2 [4 bytes, 20 bytes]",
            ),
        ];
        let leaking: Vec<&str> = cases
            .iter()
            .filter(|(_, text, _)| holds(text, secret))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(leaking.is_empty(), "these hold the payload: {leaking:?}");
        let misshapen: Vec<&str> = cases
            .iter()
            .filter(|(_, text, shape)| !text.contains(shape))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(misshapen.is_empty(), "not kind and length: {misshapen:?}");
    }
}
