# Lane f08 status (zc-net, client side)

Checked 2026-11-25. `ZC_LANE=f08 ./x mine -p zc-net`: 0 diagnostics in f08 files, whole build 0 errors and
0 warnings. `./x clippy -p zc-net`: 0 diagnostics in f08 files. `ZC_LANE=f08 timeout 300 ./x test -p zc-net`:
`test result: ok. 255 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.22s`
(the whole crate, f09 included; the 134 tests of the f08 files are in the table below). The socket and timer
modules (client, body, http1, dns, tls, sse) also passed 12 of 12 repeated runs.

- crates/zc-net/src/error.rs: done (375 lines, 6 tests)
- crates/zc-net/src/url.rs: done (2359 lines, 16 tests; 220 href vectors, 16 component vectors, form and percent vectors, all taken from bun's `URL`/`URLSearchParams` with `lanes/f08/url_probe.mjs`)
- crates/zc-net/src/headers.rs: done (441 lines, 9 tests)
- crates/zc-net/src/dns.rs: done (329 lines, 10 tests)
- crates/zc-net/src/tls.rs: unverified: no live TLS handshake could be run (no certificate generator, no TLS server key). Configuration building, extra-CA PEM loading (a real public root), error-code mapping, the handshake driver against a plain-text peer and against a silent peer (interrupted by socket shutdown) are tested; a successful handshake and a certificate verification against a real chain are not (365 lines, 8 tests)
- crates/zc-net/src/http1.rs: done (1857 lines, 25 tests; chunked bodies split at every byte boundary, heads split at every byte boundary, header limits, obs-fold, 1xx, keep-alive rules, cancellation and idle watchdog on loopback and on a FakeClock)
- crates/zc-net/src/body.rs: done (737 lines, 16 tests; cancellation in the middle of a streamed body returns in under 200 ms, idle timeout, total timeout, limit, compressed-body rejection)
- crates/zc-net/src/client.rs: unverified: the HTTPS path (TLS to an origin, `https://` proxies, CONNECT followed by a TLS handshake) is only tested up to the failing handshake for the same reason as tls.rs; everything over plain HTTP on 127.0.0.1 is tested (2017 lines, 34 tests: keep-alive reuse, stale-connection retry, redirects, 101, SSE through the client, connect timeout via a saturated accept queue, cancel during connect, idle and total timeouts, IPv6 loopback race, absolute-form proxying, SOCKS5 and SOCKS5h tunnels through a loopback proxy, CONNECT request line)
- crates/zc-net/src/sse.rs: done (880 lines, 10 tests; 33 fixtures observed with `REF/eventsource-parser` 3.1.0 through `lanes/f08/sse_probe.mjs`, each also fed split at every byte boundary)

## Deviations from docs/FOUNDATIONS.md f08

- `Body::read_to_end(limit)` takes no token: the token of `Client::send` governs it (as it does every read of the body). `read_to_end_with(limit, &CancelToken)` adds a per-call token.
- `ClientOptions` has more fields than the contract lists (`clock`, `max_idle_per_host`, `idle_ttl`, `limits`); `tls` is `Option<TlsConfig>`; `proxy` is f09's `ProxyConfig` and is used through its `decide` and `ProxyEndpoint::tunnel` API. Defaults are those of undici: connect 10 s, idle 300 s, no total timeout.
- `TlsConfig::new(extra_ca_pem)` adds the extra certificates to the bundled roots; Node's `ca` option replaces the default store.
- `NetError` has four variants beyond the contract (`InvalidUrl`, `Unsupported`, `TooLarge`, `TooManyRedirects`); `Timeout(Phase)` with `Phase` = Dns, Connect, Tls, Request, Headers, Body, Total.
- `SseEvent.retry` is the `retry:` value of the event's block; the stream-level value is `SseParser::retry_ms()`. `finish()` ends a line held back by a final CR (the package keeps it pending for ever); unterminated lines and events are dropped, as the package's stream wrapper does. The parser works on bytes (UTF-8 per line, BOM dropped) and its buffer limit counts bytes.
- URL: host names are lowercased and punycoded but not run through the UTS 46 mapping table (soft hyphens are not removed, no NFC); Windows drive-letter rules of `file:` URLs are not implemented. Everything else matches bun's `URL` on the vectors.
- The 250 ms delay between connection attempts to successive addresses is real time (a `poll` timeout), not clock time; every user-visible timeout runs on the `Clock`.
- Redirects are `Manual` by default and followed only with `Redirect::Follow`; URLs with credentials are refused (as `fetch` does); a `Transfer-Encoding` request header is refused.

## Not implemented (not asked for, stated so nobody assumes it)

HTTP/2, content decoding (a compressed body fails its first read with `Unsupported`, status and headers stay readable), `Expect: 100-continue`, streaming request bodies (request bodies are byte vectors), cookies, caching.

## Open points for the integration lanes

- A live TLS handshake against a real server (any HTTPS endpoint, or a loopback rustls server with a test certificate) has to be run once by a lane that has a certificate; until then HTTPS is unverified.
- Hardware verification does not apply (no GPU or card work in this lane).

## Notes

- Tests use loopback servers inside the test modules only (`http1::testutil`, shared by body and client tests); no test sleeps longer than 150 ms and none touches a remote host. The connect-timeout test needs a kernel that drops SYNs once a listener's accept queue is full (true on this host); it prints a note and returns if it cannot saturate the queue.
- The only `unsafe` is in client.rs (socket(2), connect(2), `OwnedFd::from_raw_fd`), each with a SAFETY comment. Every production thread is started through `zc_rt::registry` (the DNS helper); the std threads are in test modules and are joined.
- `lanes/f08/API.md` lists every public item for lane f09.
