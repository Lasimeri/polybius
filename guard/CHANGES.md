# Guard and allowlist changes

| Date | Change | Reason |
|---|---|---|
| 2026-11-24 | Initial allowlist: 84 crate names (14 direct dependencies) | Stage 0 of the port plan |

## 2026-11-26: workspace crate `xksm`

The workspace crate `xksm` (XKS-Memory built in: its C core vendored under `crates/xksm/c`, compiled by the crate's build script with the `cc` crate that is already in the allowlist, linked to the bundled SQLite) joins the names the lock check and the gate accept as workspace crates, and the crates that may carry a build script (`COORD_CRATES`). No crate was added to the allowlist; `cc` and `libsqlite3-sys` were already in it as dependencies of rusqlite.
