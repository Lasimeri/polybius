# Lane f09 status (zc-net: proxy, server, WebSocket, fetch)

Checked 2026-11-25 with `ZC_LANE=f09 ./x mine -p zc-net` (0 errors, 0 warnings, whole build) and
`ZC_LANE=f09 timeout 300 ./x test -p zc-net <module>::` (all pass); clippy with `--all-targets`
reports nothing in these files.

crates/zc-net/src/proxy.rs: done (2285 lines, 42 tests pass). NO_PROXY, ProxyConfig, CONNECT, SOCKS4/4a/5, and the client path through an HTTP proxy and a SOCKS5 proxy. unverified: an https target through a CONNECT proxy end to end (the test kit has no TLS server; the CONNECT exchange itself is tested on loopback), an `https://` proxy (TLS to the proxy).
crates/zc-net/src/server.rs: done (2181 lines, 26 tests pass). Keep-alive, chunked and Content-Length bodies, limits (413, 431, 408, 503), SSE and chunked streaming, cancellation of `serve` in under 200 ms.
crates/zc-net/src/ws.rs: done (2397 lines, 38 tests pass). RFC 6455 frames, handshake (server `accept`, client `connect` through `Client`), fragmentation, ping and pong, close codes, cancellable `recv` in under 200 ms. unverified: a `wss://` connection (TLS transport) and a WebSocket through a proxy: no TLS server in the kit; see REQUESTS.md for the `ws://`-through-HTTP-proxy defect in client.rs.
crates/zc-net/src/fetch.rs: done (1025 lines, 15 tests pass). Methods, bodies, redirect modes (own loop, spec rules), text, json, bytes, streaming, timeout and cancellation against the loopback server.

Whole crate today: `test result: FAILED. 247 passed; 7 failed` and all 7 failures are in lane f08's
modules (client::tests::error_for_status_and_text_decoding,
client::tests::manual_redirects_are_returned_and_followed_redirects_resolve_location,
http1::tests::{chunked_bodies_decode_byte_by_byte_and_with_tiny_output_buffers,
chunked_bodies_decode_when_split_at_every_byte_boundary, heads_split_at_every_byte_boundary_parse_the_same,
upgraded_connections_deliver_buffered_bytes_first}, tls::tests::certificate_failures_map_to_node_codes).
None of the 121 tests of this lane failed in any of seven full runs (one single-threaded, six parallel).

Deviations from docs/FOUNDATIONS.md section f09 (all additions or narrowings, listed in the file headers):
- `Server::bind` returns `NetResult<Server>`; `serve` returns `Err(Cancelled)` after cancellation.
- `WebSocket` methods take `&self` (one reader thread and several senders); `close(code, reason)` takes no token and waits at most `WsOptions::close_timeout`.
- `FetchResponse::text/json/bytes` consume the response and use the token of the `fetch` call; a streaming body is `into_stream()` with `next(&cancel)`.
- NO_PROXY: CIDR, whitespace separators, no suffix match on IP literals, ports in `[v6]:port` honoured (the TypeScript matcher differs in these four points).
- A proxy that answers CONNECT with a non-2xx status is `NetError::Status`, not a replayed response.
