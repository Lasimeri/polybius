# Guard and allowlist changes

| Date | Change | Reason |
|---|---|---|
| 2026-11-24 | Initial allowlist: 84 crate names (14 direct dependencies) | Stage 0 of the port plan |

## 2026-11-26: workspace crate `xksm`

The workspace crate `xksm` (XKS-Memory built in: its C core vendored under `crates/xksm/c`, compiled by the crate's build script with the `cc` crate that is already in the allowlist, linked to the bundled SQLite) joins the names the lock check and the gate accept as workspace crates, and the crates that may carry a build script (`COORD_CRATES`). No crate was added to the allowlist; `cc` and `libsqlite3-sys` were already in it as dependencies of rusqlite.

## 2026-12-21: `zc-adapters` depends on `zc-aisdk`

`crates/zc-adapters/Cargo.toml` gains the path dependency `zc-aisdk = { path = "../zc-aisdk" }`. The original's adapters package depends on the AI SDK, and `zc-aisdk` is that SDK's replacement; the model adapter under `crates/zc-adapters/src/model/` calls it. No package joins the allowlist: `Cargo.lock` changes by one dependency line of the package `zc-adapters` (112 packages before and after). `zc-aisdk` depends on `zc-rt`, `zc-json`, `zc-schema` and `zc-net` only, so no cycle arises. Measured on the whole workspace before landing: clippy 0 errors; every gate check other than the pinned hashes passed.

## 2026-12-21: `./x test` runs under a fresh, empty HOME

`./x test` creates a new directory under the lane's target directory (`target/<lane>/test-home/<stamp>-<pid>`) and runs `cargo test` with `HOME` set to it. Reason: code under test derives paths from `HOME` (the command execution adapter's output directory `~/.zcodium/cli/tmp`, its shell snapshots under `~/.zcodium/cli/exec/shell-snapshots`, the subagent output root `~/.zcodium/cli/agents`), and tests that ran a shell command wrote there in the home of whoever ran the tests. Measured on one full workspace run at commit `2111af5`: 16 output directories, 16 shell snapshot files and 1 subagent output directory, 58 entries in all; with the fresh HOME the same run passes the same 4,121 tests and adds 0 entries to the real directory. `build`, `check` and `clippy` are unchanged. A test that needs a file of the real home must be given that file's path explicitly.

## 2026-12-22: the crate `xksm` carries XKS-Memory 1.0.0 and no longer links SQLite

`crates/xksm/Cargo.toml` drops the dependency `libsqlite3-sys`: the 1.0.0 core keeps its store in a directory of its own format and has no SQLite code. `Cargo.lock` loses that one line in the dependency list of the package `xksm`; no package is added or removed (`libsqlite3-sys` stays in the lock for `rusqlite`). `crates/xksm/build.rs` compiles the new set of vendored C files: the library target of XKS-Memory commit 68b3e11 (39 sources) and the crate's own `layout.c` and `glue.c`. The allowlist is unchanged (84 names). Reason: the built-in memory follows the installed XKS-Memory, and the crate's test against the installed tool compares the two.

## 2026-12-22: `./x clippy-mine` fails loudly when cargo fails

`./x clippy-mine` printed "(no clippy findings in lane ...'s files)" whenever no line of the output named a file of the lane, also when cargo had stopped at a compile error in another crate and the lane's own files were never checked. A lane then reported a clean clippy for a commit that the coordinator's whole-workspace run rejected (commit b5504b3: one `type_complexity` finding in a test file, while another lane's unfinished files broke the build for some minutes). Now the command keeps cargo's exit status: when it is not 0 it prints a line that says the run failed and that later files were not checked, and exits with status 1.

## 2026-12-22: `polybius` depends on `zc-cli`

`crates/polybius/Cargo.toml` gains the path dependency `zc-cli = { path = "../zc-cli" }` and `Cargo.lock` gains the line `"zc-cli",` in the dependency list of the package `polybius`. Reason: the headless prompt mode (`polybius -p`) is the port of the original's command line package, and that port lives in the crate `zc-cli`; the binary calls the port and carries no second implementation of it. `zc-cli` is a workspace crate that every workspace build already compiled, so no package joins the lock and the allowlist is unchanged; `zc-cli` does not depend on `polybius`, so there is no cycle. Requested by lane t23 (request R-T23-1).

## 2026-12-22: `zc-cli` depends on `zc-services`; `zc-services` depends on `ring`

`crates/zc-cli/Cargo.toml` gains the path dependency `zc-services = { path = "../zc-services" }`: the original's command line entry (`packages/cli/src/main.ts`, line 17) imports the data root initializer from the services package, and the port of that initializer lives in `zc-services`. `crates/zc-services/Cargo.toml` gains `ring.workspace = true`: the original's `packages/services/src/paths.ts` computes the workspace hash with SHA-256 (`getWorkspaceHash`), and `ring` is the allowlisted crate that supplies SHA-256 to five other workspace crates already. `Cargo.lock` gains the line `"zc-services",` in the dependency list of `zc-cli` and the line `"ring",` in that of `zc-services`. No package joins the lock, the allowlist is unchanged, and there is no cycle (`zc-services` depends on neither `zc-cli` nor `zc-bootstrap`). Requested by lane t23 (requests R-T23-4 and R-T23-5).
