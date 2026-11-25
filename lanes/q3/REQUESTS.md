# Lane q3 requests

## 1. Dependencies (Cargo.toml edits, coordinator only; repeats lane s04's request 1)

- `crates/zc-provider/Cargo.toml`: add `zc-net = { path = "../zc-net" }`.
- `crates/zc-provider-node/Cargo.toml`: add `zc-net = { path = "../zc-net" }` and `ring.workspace = true`.

Why: `new URL(...)` (WHATWG, bun-pinned `zc_net::url::Url`) in
`zc-provider/src/config/model_config.rs` (`normalizeBaseURLForRuleMatch`: host case, default port,
search/hash split decide which provider-site rule matches), `zc-provider-node/src/zcode_builtin_cache_paths.rs`
(`url.origin`), `zcode_builtin_download.rs` (`new URL(path, origin)`, `searchParams.set`, protocol /
username / password of the CDN URL); `createHash("sha256")` (`ring::digest::SHA256`) in
`zcode_builtin_cache_paths.rs` and `zcode_builtin_provider_config_source.rs`. `zc-net` depends only on
`zc-rt` and `zc-json`, `ring` is already a workspace dependency (zc-shared, zc-net): no cycle, no new
crate in the lock file. Until the edit lands these files report unresolved `zc_net` / `ring` paths
and nothing else.

## 2. zc-shared items (lanes q1 / q2)

See the section "Items used from zc-shared" in `lanes/q3/STATUS.md` for the exact names my files
call; anything missing when zc-shared compiles is listed here.
