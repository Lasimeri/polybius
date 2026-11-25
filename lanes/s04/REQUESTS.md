# Lane s04 requests

## 1. Dependencies (Cargo.toml edits, coordinator only)

`crates/zc-provider/Cargo.toml`: add `zc-net = { path = "../zc-net" }`.
`crates/zc-provider-node/Cargo.toml`: add `zc-net = { path = "../zc-net" }` and `ring.workspace = true`.

Reasons (all three are in files of this lane, each isolated in one small private function so that
a different provider of the same primitive can be swapped in):

- `zc_net::url::Url` (WHATWG parser, bun-pinned by lane f08) for `new URL(...)`:
  `config/model_config.rs` (`normalizeBaseURLForRuleMatch`: host case, default port, search and
  hash split), `zcode_builtin_cache_paths.rs` (`normalizeZCodeBuiltinEndpointOrigin`: protocol,
  origin), `zcode_builtin_download.rs` (`new URL("/api/v1/client/configs", origin)`,
  `searchParams.set`, protocol / username / password checks on the CDN URL).
  `zc-net` depends only on `zc-rt` and `zc-json`, so there is no cycle (lane o1 asked the same for
  `zc-shared`).
- `ring::digest::SHA256` for `createHash("sha256")` in `zcode_builtin_cache_paths.rs`
  (`createZCodeBuiltinEndpointKey`) and `zcode_builtin_provider_config_source.rs` (`sourceKey`).
  `ring` is already a workspace dependency of `zc-shared` and `zc-net`.

Until the edit lands, these three files report unresolved `zc_net` / `ring` paths; every other
diagnostic in them is clean (checked with the lane harness, `lanes/s04/harness/run.sh`, which
passes both crates as `--extern`).

## 2. Unported foreign files my files import (predicted names, see STATUS.md)

Listed in `lanes/s04/STATUS.md` ("Foreign items my files use").
