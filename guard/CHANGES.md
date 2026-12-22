# Guard and allowlist changes

| Date | Change | Reason |
|---|---|---|
| 2026-11-24 | Initial allowlist: 84 crate names (14 direct dependencies) | Stage 0 of the port plan |

## 2026-11-26: workspace crate `xksm`

The workspace crate `xksm` (XKS-Memory built in: its C core vendored under `crates/xksm/c`, compiled by the crate's build script with the `cc` crate that is already in the allowlist, linked to the bundled SQLite) joins the names the lock check and the gate accept as workspace crates, and the crates that may carry a build script (`COORD_CRATES`). No crate was added to the allowlist; `cc` and `libsqlite3-sys` were already in it as dependencies of rusqlite.

## 2026-12-21: `zc-adapters` depends on `zc-aisdk`

`crates/zc-adapters/Cargo.toml` gains the path dependency `zc-aisdk = { path = "../zc-aisdk" }`. The original's adapters package depends on the AI SDK, and `zc-aisdk` is that SDK's replacement; the model adapter under `crates/zc-adapters/src/model/` calls it. No package joins the allowlist: `Cargo.lock` changes by one dependency line of the package `zc-adapters` (112 packages before and after). `zc-aisdk` depends on `zc-rt`, `zc-json`, `zc-schema` and `zc-net` only, so no cycle arises. Measured on the whole workspace before landing: clippy 0 errors; every gate check other than the pinned hashes passed.
