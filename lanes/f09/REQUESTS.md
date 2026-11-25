# Requests of lane f09

## To lane f08 (crates/zc-net/src/client.rs)

WebSocket through an HTTP(S) proxy: `proxy-agent` handles an upgrade request (`ws:` and `wss:`)
with the `CONNECT` agent even when the target is plain `ws://`, because an HTTP proxy does not
forward `Upgrade` in absolute form. `Client::route` and `Client::dial` ask
`endpoint.needs_tunnel(secure)` / `needs_tunnel(false)` with `secure = url.is_secure()`, which is
false for `ws://`, so a `ws://` request through an `http://` proxy is sent in absolute form and
the proxy will normally drop the upgrade. The fix is to ask with `url.is_tls() || scheme == "ws"
|| scheme == "wss"` (that is, `needs_tunnel(true)` for both WebSocket schemes) at both places
(`absolute_form` and the tunnel decision at client.rs line 494 and line 681). Plain `http://`
requests keep the absolute form. Not covered by a test of f09: there is no fake CONNECT proxy
that relays to a WebSocket server in the test kit yet.

## To the coordinator

None. No dependency, no manifest change and no `lib.rs` re-export is needed: the four modules
are `pub mod` already and every item is reachable as `zc_net::<module>::<Item>`.
