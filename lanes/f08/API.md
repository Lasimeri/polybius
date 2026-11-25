# zc-net client side (lane f08): public API for lane f09

Every item below is written, compiles with zero diagnostics and has tests. Names are final.
Module paths are `zc_net::<module>::<item>`; `NetResult<T>` is `Result<T, NetError>`.

## error.rs

```rust
pub enum Phase { Dns, Connect, Tls, Request, Headers, Body, Total }       // name(), Display
pub enum NetError {
    Cancelled(CancelReason), Timeout(Phase), InvalidUrl(String),
    Dns { host: String, message: String }, Connect { target: String, source: io::Error },
    Tls { code: &'static str, message: String }, Protocol(String),
    Status { status: u16, status_text: String }, Unsupported(String),
    TooLarge { limit: usize }, TooManyRedirects { limit: u8 }, Io(io::Error),
}
pub type NetResult<T> = Result<T, NetError>;
impl NetError { is_cancelled() is_timeout() is_tls()
    code() -> &'static str      // Node-style: ECONNRESET, ENOTFOUND, ETIMEDOUT, CERT_HAS_EXPIRED, ...
    from_io_checked(io::Error, &CancelToken) -> NetError }   // Cancelled when the token fired
impl From<io::Error>, From<zc_rt::RtError>, From<UrlError> for NetError
pub fn io_code(&io::Error) -> &'static str
```

## url.rs

```rust
pub struct Url;   // Clone, Eq, Hash, Display, FromStr. WHATWG parser; 220 vectors checked against bun's URL
Url::parse(&str) -> Result<Url, UrlError>      Url::parse_with_base(&str, Option<&Url>)
url.join(&str) -> Result<Url, UrlError>        // new URL(rel, url)
url.scheme() username() password() hostname() /* IPv6 with brackets */ host() /* host[:port] */
url.host_bare() -> Option<&str> /* no brackets: DNS, SNI, SOCKS */ port() /* explicit non-default */
url.port_or_default() origin() pathname() query() -> Option<&str> search() -> String
url.fragment() hash() -> String href() without_fragment() path_and_query() /* request target */
url.is_special() is_http() is_secure() /* https, wss */
url.set_path(&str) set_query(Option<&str>) set_fragment(Option<&str>) set_port(Option<u16>) set_credentials(&str, &str)
url.query_pairs() append_query_pair(&str,&str) set_query_pairs(&[(K,V)])
url.to_file_path() -> Option<PathBuf>      Url::from_file_path(&Path) -> Option<Url>
pub fn encode_uri_component(&str) encode_uri(&str) decode_uri_component(&str) -> Option<String>
pub fn percent_decode(&str) -> Vec<u8>   percent_decode_lossy(&str) -> String
pub fn form_urlencode(&[(K,V)]) -> String   form_urldecode(&str)   search_params(&str) /* URLSearchParams ctor */
pub struct QueryBuilder { new() push(&mut self,&str,&str) append(self,&str,&str)->Self is_empty() finish() }
pub struct UrlError { kind() -> UrlErrorKind, input() }
```

## headers.rs

```rust
pub struct Headers;   // Default, Clone, Eq; case-insensitive, ordered, multi-valued, original spelling kept
Headers::new() with_capacity(n) from_pairs(iter of (K: Into<String>, V: Into<String>))
h.append(n, v) set(n, v) set_if_absent(n, v) remove(n) -> usize extend_from(&Headers)
h.get(n) -> Option<&str> /* first */ get_all(n) get_combined(n) -> Option<String> /* ", " */
h.contains(n) len() is_empty() iter() -> (&str,&str)  (also IntoIterator for &Headers)
h.tokens(n) -> Vec<String> /* lowercase comma list */ has_token(n, t) content_length() -> NetResult<Option<u64>>
h.to_lowercase_record() validate() -> NetResult<()>
pub fn is_valid_name(&str) -> bool   pub fn is_valid_value(&str) -> bool
```

## dns.rs

```rust
pub fn resolve(host: &str, port: u16, cancel: &CancelToken, timeout: Duration) -> NetResult<Vec<SocketAddr>>
pub fn interleave(Vec<SocketAddr>) -> Vec<SocketAddr>     // first family leads, then alternate (RFC 8305)
```
IP literals skip the lookup; the lookup runs on a `zc_rt::registry` thread and is abandoned on
cancel or timeout (`Cancelled`, `Timeout(Phase::Dns)`).

## tls.rs

```rust
pub struct TlsConfig;  // Clone (Arc inside)
TlsConfig::new(extra_ca_pem: Option<&[u8]>) -> NetResult<TlsConfig>   // webpki roots + extra PEM certs
cfg.extra_roots() -> usize
cfg.connect<S: Io>(&self, stream: S, host: &str) -> NetResult<TlsStream<S>>   // handshake done on return
pub struct TlsStream<S: Io>;  Read + Write + Io;  protocol_version() -> Option<&'static str>
pub fn classify_io_error(io::Error) -> NetError    // rustls error inside an io::Error -> Tls { code, .. }
```
Failures carry codes such as `CERT_HAS_EXPIRED`, `UNABLE_TO_VERIFY_LEAF_SIGNATURE`,
`ERR_TLS_CERT_ALTNAME_INVALID` (every code contains `CERT` or `TLS` or is
`UNABLE_TO_VERIFY_LEAF_SIGNATURE`, the codes `isTlsFailure` in `failure-tls.ts` accepts).

## http1.rs

```rust
pub trait Io: Read + Write + Send + 'static { fn socket(&self) -> &TcpStream; }
impl Io for TcpStream, Box<dyn Io>, TlsStream<S: Io>, Upgraded
pub struct Upgraded;  Read + Write + Io + Debug       // the stream after 101; buffered bytes are read first
pub struct Limits { max_head_bytes, max_headers, max_line_bytes, max_trailer_bytes, max_interim }  // Default
pub struct Conn;  // buffered connection: socket() buffered() consume(n) fill() read(&mut [u8]) write_all(&[u8]) looks_alive()
pub fn encode_request(method, target, &Headers, body: &[u8]) -> NetResult<Vec<u8>>
pub fn read_response_head(&mut Conn, &Limits) -> NetResult<ResponseHead>     // skips 1xx except 101
pub fn framing(method, &ResponseHead) -> NetResult<Framing>   pub fn keep_alive(&ResponseHead) -> bool
pub fn unsupported_coding(&ResponseHead) -> Option<String>
pub struct ChunkDecoder;  // read(&mut Conn, &mut [u8], &Limits) -> NetResult<usize>, take_trailers()
```

`Io::socket()` is the TCP socket underneath: to make a blocked read of an `Upgraded` stream return,
register `cancel.on_cancel` with a `try_clone()` of it and `shutdown(Both)`.

## body.rs

```rust
pub struct Body;  Debug
Body::empty()   Body::from_bytes(Vec<u8>)
body.read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> NetResult<usize>   // Ok(0) = end
body.read_to_end(&mut self, limit: usize) -> NetResult<Vec<u8>>                  // TooLarge past limit
body.read_to_end_with(&mut self, limit: usize, cancel: &CancelToken) -> NetResult<Vec<u8>>
body.content_length() -> Option<u64>   body.is_finished() -> bool   body.trailers() -> Option<&Headers>
body.abort()                                                     // closes the connection
body.reader(&mut self, cancel: &CancelToken) -> BodyReader       // io::Read; NetError inside io::Error::other
```

The token given to `Client::send` stays in force while the body is read: cancelling it, or a
timeout, makes the blocked `read` return `Cancelled` / `Timeout(Phase::Body | Phase::Total)` within
milliseconds. `read` also takes a token for that call (firing it stops the request the same way). An
error ends the body and closes the connection. A body of a compressed response fails its first read
with `Unsupported` (status and headers stay readable). Dropping an unfinished body closes the
connection; a finished body returns it to the pool.

## client.rs

```rust
pub struct ClientOptions {
    pub connect_timeout: Option<Duration>,   // dns + tcp + proxy tunnel + tls handshake. Default 10 s
    pub idle_timeout: Option<Duration>,      // no progress of a read/write. Default 300 s
    pub total_timeout: Option<Duration>,     // whole request incl. body. Default None
    pub proxy: Option<ProxyConfig>,          // f09's type: decide() / ProxyEndpoint::tunnel()
    pub tls: Option<TlsConfig>,              // None = webpki roots, built on first https use
    pub user_agent: Option<String>,
    pub clock: Arc<dyn Clock>,               // every timeout runs on it (SystemClock by default)
    pub max_idle_per_host: usize,            // 8
    pub idle_ttl: Duration,                  // 30 s
    pub limits: Limits,
}                                            // Default, Clone, Debug
pub struct Client;  // Clone (Arc inside), Send + Sync, Debug
Client::new(ClientOptions) -> Client   client.options() -> &ClientOptions   client.close_idle()
client.send(&self, Request, &CancelToken) -> NetResult<Response>

pub struct Request { pub method: String, pub url: Url, pub headers: Headers, pub body: Vec<u8>,
    pub redirect: Redirect, pub connect_timeout: Option<Duration>, pub idle_timeout: Option<Duration>,
    pub total_timeout: Option<Duration> }    // timeouts: None = client value, Some(ZERO) = disabled
Request::new(method: &str, url: Url)  Request::get(url)  Request::post(url, body)
req.header(name, value) -> Request   req.with_body(Vec<u8>) -> Request   req.with_redirect(Redirect) -> Request
pub enum Redirect { Manual /* default */, Follow { max: u8 } }
pub struct Response { pub status: u16, pub status_text: String, pub headers: Headers,
                      pub url: Url /* final */, pub redirected: bool, pub body: Body }   // Debug
resp.ok()   resp.error_for_status(self) -> NetResult<Response> /* 4xx, 5xx -> NetError::Status */
resp.bytes(self, limit) -> NetResult<Vec<u8>>   resp.text(self, limit) -> NetResult<String>
resp.into_upgraded(self) -> NetResult<Upgraded> // only for 101 Switching Protocols
```

Added to every request when absent: `Host`, `Accept-Encoding: identity`, `User-Agent` (when set),
`Content-Length` (always recomputed). `Transfer-Encoding` in a request is refused. URLs with
credentials are refused (as `fetch` does). `ws`/`wss` URLs are accepted and run over http/https.

Redirects: only with `Redirect::Follow`; 303 (and 301/302 after POST) become GET without body;
`Authorization`, `Cookie`, `Proxy-Authorization` are dropped when the origin changes.

Proxy use (f09's API, as implemented in `client.rs`): `ProxyConfig::decide(scheme, host, url.port())`;
for a `Proxy` decision the client connects to `endpoint.host:endpoint.port` (racing addresses),
wraps the socket in TLS when `endpoint.is_tls()`, then `endpoint.tunnel(&mut stream, host, port,
cancel)` when `endpoint.needs_tunnel(target_is_tls)` (host passed as an IP literal when
`endpoint.resolves_locally()`), or sends an absolute-form request line plus
`Proxy-Authorization: endpoint.authorization()` for a plain `http` target. TLS to the origin runs
inside the tunnel. The stream handed to `tunnel` is cancellable.

Keep-alive pool per (scheme, host, port, proxy); a pooled connection is probed (non-blocking
peek) before reuse; a reused connection that fails before any response byte is retried once.

## sse.rs

```rust
pub struct SseEvent { pub event: Option<String>, pub data: String, pub id: Option<String>, pub retry: Option<u64> }
pub enum SseIssue { UnknownField(String), InvalidRetry(String), MaxBufferExceeded { limit: usize } }  // kind() -> package error type
pub struct SseParser;  SseParser::new()  SseParser::with_max_buffer(usize)
parser.feed(&mut self, &[u8]) -> Vec<SseEvent>      parser.finish(&mut self) -> Vec<SseEvent>
parser.reset() is_terminated() retry_ms() -> Option<u64> take_comments() -> Vec<String> take_issues() -> Vec<SseIssue>
pub struct SseStream;  SseStream::new(Body)  SseStream::with_parser(Body, SseParser)
stream.next(&mut self, &CancelToken) -> NetResult<Option<SseEvent>>   // Ok(None) = end of stream
stream.parser_mut() -> &mut SseParser   stream.into_body() -> Body
```
Behaviour pinned to `eventsource-parser` 3.1.0 with fixtures observed through bun
(`lanes/f08/sse_probe.mjs`); the parser takes bytes (UTF-8 decoded per line, BOM dropped).
