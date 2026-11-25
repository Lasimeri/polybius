# zc-net, lane f09: proxy, server, WebSocket, fetch (public API)

Everything is blocking; every call that can wait takes a `&CancelToken` and returns
`NetError::Cancelled` within about 25 ms of the token firing (the proxy handshakes, `serve` and
`recv` within 200 ms in the tests).

## proxy.rs

```rust
ProxyConfig::none() / from_settings(http_proxy: Option<&str>, no_proxy: Option<&str>)
ProxyConfig::from_env(iter of (name, value))                      // ZCODE_HTTP_PROXY, ZCODE_NO_PROXY
ProxyConfig::from_env_with_captured_user_proxy(iter)              // + ZCODE_TOOL_ENV_PASSTHROUGH_JSON fallback (web fetch)
ProxyConfig::resolve(http_proxy, no_proxy, env, captured_fallback: bool)
config.decide(scheme, host, port: Option<u16>) -> NetResult<ProxyDecision>   // ws/wss count as http/https
config.for_url(&Url) -> NetResult<ProxyDecision>     config.is_configured()
enum ProxyDecision<'a> { Direct { no_proxy_matched }, Proxy { endpoint: &'a ProxyEndpoint, source: &'a str } }
ProxyEndpoint::parse(&str)   // http, https, socks, socks4, socks4a, socks5, socks5h; no scheme = http
endpoint.{scheme, host, port, username, password}  credentials()  authorization()  is_tls()
endpoint.resolves_locally()  needs_tunnel(target_is_tls)
endpoint.tunnel(&mut stream, host, port, &cancel)    // CONNECT or SOCKS on a connected stream
http_connect / socks5_connect / socks4_connect       // the handshakes over any Read + Write
NoProxy::parse(&str).matches(host, port)             // * , domains, .suffix, *.suffix, host:port, CIDR, IP, [v6]
basic_auth_value(user, pass)
```

An unusable proxy (unknown scheme, malformed credentials) makes `decide` fail with
`Unsupported`: a request never silently goes direct. A value that is not a URL at all is skipped.

## server.rs

```rust
Server::bind(addr) -> NetResult<Server>   .local_addr()   .with_limits(ServerLimits)
server.serve(handler, &cancel) -> NetResult<()>      // Err(Cancelled) after every connection thread ended
trait Handler: Fn(&mut IncomingRequest, &mut ResponseWriter) -> NetResult<()> (closures qualify)
IncomingRequest { method, target, headers, peer }  path() query() query_pairs() header(n) cancel()
  read_body(buf) read_body_all() read_body_limited(n) read_body_text() read_body_json()
ResponseWriter  status(c) reason(s) header(n, v) headers_mut()  send(bytes) send_text(s) send_json(&Value)
  start_stream() write_chunk(b) finish()   start_sse() send_event(event, data, id) send_comment(s) send_retry(ms)
ServerLimits { max_header_bytes, max_header_count, max_body_bytes, max_connections,
               header_timeout, idle_timeout, body_timeout, write_timeout }
```

One thread per connection (`zc_rt::registry`), keep-alive, HTTP/1.0, `Expect: 100-continue`,
chunked request bodies, HEAD. A handler that blocks on something other than the socket must watch
`request.cancel()`.

## ws.rs

```rust
accept(&mut request, &mut response, &WsOptions) -> NetResult<WebSocket>     // server side, from inside a handler
connect(&Client, "ws://...", &WsOptions, &cancel) -> NetResult<WebSocket>    // client side, via the Client (proxy, TLS)
ws.send_text(s) send_binary(b) send_ping(p) recv(&cancel) -> NetResult<Message> close(code, reason) abort() protocol() is_closed()
enum Message { Text(String), Binary(Vec<u8>), Ping(Vec<u8>), Pong(Vec<u8>), Close(Option<CloseFrame>) }
WsOptions { max_message_bytes, write_timeout, close_timeout, handshake_timeout, protocols, headers, origin, allowed_origins }
```

All methods take `&self`: one thread may block in `recv` while others send (`Arc<WebSocket>`).
Pings are answered inside `recv`; the peer's close frame is answered before `Message::Close` is
returned. A cancelled `recv` leaves the connection usable. Frame level pieces (`FrameDecoder`,
`encode_frame`, `Assembler`, `accept_key`) are public for tests.

## fetch.rs

```rust
fetch(&Client, FetchRequest, &cancel) -> NetResult<FetchResponse>
FetchRequest { method, url: String, headers, body: Option<FetchBody>, redirect: RedirectMode, timeout, max_body_bytes }
FetchRequest::{new, get, post, header, json_body, redirect}      FetchBody::{Bytes, Text, Form}
RedirectMode::{Follow (default, 20 hops), Manual, Error}
FetchResponse { status, status_text, headers, url, redirected }  ok() text() json() bytes() into_stream() into_body() error_for_status()
ByteStream::next(&cancel) -> NetResult<Option<Vec<u8>>>
```

`text()`, `json()` and `bytes()` consume the response and honour the token given to `fetch`.
