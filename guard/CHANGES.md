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

## 2026-12-22: `./x js` refuses a home outside the project

`./x js` stops with exit status 78 before bun starts unless `HOME` lies inside the project root, and it refuses a `HOME` that holds a `..` component. Reason: bun fills its package cache under `HOME` before the first line of a script runs, and the original under test keeps its data root under `HOME`; the wrapper set no `HOME`, so a probe that was started without one of its own ran with the real home. Measured on 2026-12-22: 704 entries changed that day in the bun cache of the real home, and a probe of the original left a directory `cli/rollout` with one model request record in the original's data root there (created 04:10, last written 05:18). Controls after the change: the real home, a path with `..`, no `HOME` at all and a path that only starts like the project root each give exit status 78 and leave 0 new entries in the real home; a home under `target/` runs. A probe is started as `HOME=$PWD/lanes/<lane>/scratch/home ./x js <script>`.

## 2026-12-24: `zc-tui` depends on `zc-libs`

`crates/zc-tui/Cargo.toml` gains the path dependency `zc-libs = { path = "../zc-libs" }` and `Cargo.lock` gains the line `"zc-libs",` in the dependency list of the package `zc-tui`. Reason: the sidebar's list of MCP servers (`app-sidebar-mcp.tsx`, `mcpLines`) orders the names of servers with `localeCompare`, and the port of that order is the one shared comparer in `crates/zc-libs/src/locale_compare.rs`; the private comparer of `crates/zc-tui/src/app_sidebar_mcp.rs` answers 629 of the 2,103 pairs recorded under real node otherwise than node, 21 of them among the 324 pairs of ASCII alone, and becomes one call. `zc-libs` is a workspace crate that every workspace build already compiled, so no package joins the lock (112 before and after) and the allowlist is unchanged; `zc-libs` depends on `zc-rt` and `zc-regex` alone among the workspace crates, so there is no cycle. Requested by lane t18 (run 40).

## 2026-12-24: new workspace crate `zc-node-repl-host`; two more files of `zc-cua`

The original's package `apps/zcode-cli/packages/node-repl-host` (8 files, 1388 lines: the MCP server `node_repl`, through which the model's JavaScript reaches the browser) had no row in the port ledger, neither as a file to port nor as one that stays JavaScript. It gets a crate of its own, as every other package of the original has: `crates/zc-node-repl-host/Cargo.toml` in the generator's form (`ledger/tools/manifests.sh` gains its line), with path dependencies on the foundation crates and on `zc-shared`, `zc-contracts`, `zc-cua`, `zc-libs` and `zc-core`, which are the workspace packages the eight files import, plus `zc-libs` for the shared comparison in constant time. `Cargo.lock` gains the one package entry; no crate from outside the workspace joins it. Nothing depends on the new crate yet: `zc-cli` gains the edge when the server's entry point is ported.

The host imports two files of `@zcode/zcode-cua` that had no row either: `packages/zcode-cua/index.js` and `packages/zcode-cua/host-display-contract.js` (17 lines together). Both get a one-line skeleton in `crates/zc-cua/src` and a module line.

In `ledger/port.tsv` the ten new rows are made by hand, not by `ledger/tools/ledger.c`: their ids and component numbers go on from the highest ones, every row is a component of its own (no two of the ten files import each other in a circle), and the layer of the eight host rows is one above the highest layer of the ledger, because they rest on `zc-core` and nothing in the ledger imports them. The edge counts of the new row in `ledger/crates.tsv` count import statements.

Not covered by this change: eight further `.js` files of `packages/zcode-cua` (the broker and the picture-in-picture session) have no row; nothing in the ledger imports them.

## 2026-12-24: `zc-cua` depends on `zc-rt`

`crates/zc-cua/Cargo.toml` gains the path dependency `zc-rt = { path = "../zc-rt" }` (`ledger/tools/manifests.sh` gains the same edge) and `Cargo.lock` gains the line `"zc-rt",` in the dependency list of the package `zc-cua`. Reason: the original's `ComputerUseRuntimeExecuteInput` (`packages/zcode-cua/index.d.ts`, line 18) holds an abort signal, which in the port is the cancel token of `zc-rt`. No package joins the lock; `zc-rt` rests on no workspace crate, so there is no cycle.

## 2026-12-25: new workspace crate `zc-rpc`; the credential service's three files in `zc-services`

The original's package `packages/rpc` (16 files) had no row in the port ledger. Thirteen of its files are the channels between the original's processes, which have no counterpart in one process. Three are not: `foundation.ts` (events, disposables and the cancellation token; 46 files of the services package import the package for them), `buffer.ts` and `serialization.ts` (639 lines together). They get a crate of their own, as every other package of the original has: a manifest in the generator's form with path dependencies on the foundation crates only, a module file and three one-line skeletons. `Cargo.lock` gains the one package entry, none from outside the workspace.

`crates/zc-services/Cargo.toml` gains the path dependency `zc-rpc = { path = "../zc-rpc" }` (`ledger/tools/manifests.sh` gains the same edge and the generator line of the new crate) and `Cargo.lock` gains the line `"zc-rpc",` in the dependency list of `zc-services`.

Three files of the services package had no row either: `credential/credential.ts`, `credential/credentialService.ts` and `credential/providers/credentialCipherProvider.ts` (305 lines together). Each gets a one-line skeleton under `crates/zc-services/src/credential`, with two module files and one module line.

In `ledger/port.tsv` the six new rows are made by hand, not by `ledger/tools/ledger.c`: their ids and component numbers go on from the highest ones, every row is a component of its own, the layers of the three `zc-rpc` rows are 0, 0 and 1 (the serialization imports the buffer), and those of the credential rows are 82, 83 and 84, one above what each imports among the service rows. The layers of rows that import the new files are not computed again. In `ledger/crates.tsv` the column of import edges is not computed again either.

Not covered by this change: 39 further files without a row that a measuring lane listed (`lanes/t25/proposed-rows-norow.tsv`), many of them under the owner's bans.

## 2026-12-25: thirteen ledger rows for files that service skeletons import; `zc-services` depends on `zc-cua`

A measuring lane counted what each file of the original without a ledger row holds up (`lanes/t24/NOROW-HOLDS.tsv`): 42 such files are imported by service skeletons, 25 of them with a word of the owner's bans or of his open decision on account-tied features in their path. Of the 17 others, thirteen get a row and a one-line skeleton here: the eight `.js` files of `packages/zcode-cua` that had none (the broker and the picture-in-picture session, 318 lines) in `crates/zc-cua/src`; `workspaceFileEntriesCodec.ts` and `workspaceFileSearch.ts` of `packages/shared` (354 lines) in `crates/zc-shared/src`; and of `packages/services` the contract of `usage-stats` and the two files of `window-project-directory` (85 lines), with two new module files. The module lines of the three crates grow accordingly.

`crates/zc-services/Cargo.toml` gains the path dependency `zc-cua = { path = "../zc-cua" }`, because fourteen service files import the computer-use package (`ledger/tools/manifests.sh` gains the same edge), and `Cargo.lock` gains the line `"zc-cua",` in the dependency list of `zc-services`. No package is added.

In `ledger/port.tsv` the thirteen rows are made by hand, not by `ledger/tools/ledger.c`: their ids and component numbers go on from the highest ones and every row is a component of its own. The layers are NOT computed: 0 for the rows of `zc-cua` and `zc-shared`, 83 and 84 for the service rows, one above what each imports among the service rows.

Not covered by this change: the four files without a row and without a ban word that only the flagged file `node.ts` or a channel of `packages/rpc` reaches (`usageStatsService.ts`, `providerBalanceTargetResolver.ts`, and three channel files of `packages/rpc`, which are glue between processes); and the 25 files whose path holds a ban word, which wait on the owner.

## 2026-12-25: `zc-libs` depends on `zc-json`

`crates/zc-libs/Cargo.toml` gains the path dependency `zc-json = { path = "../zc-json" }` (`ledger/tools/manifests.sh` gains the same edge, and `Cargo.lock` gains the line `"zc-json",` in the entry of `zc-libs`). No package is added: the lock holds 114 packages as before.

Why: a recorded comparison with the original (`lanes/t26/session_cron_probe.out`, 105 expressions) showed that the port of croner in `crates/zc-libs/src/cron.rs` refuses eight patterns that are a date, which croner hands to the engine's `Date.parse`. The port of that function stands in `crates/zc-json/src/date.rs` (`parse_date`, `parse_date_local`). The cron library calls it; a second date parser beside it, or a parser handed in as an argument by every caller, were the alternatives and were not taken. `zc-json` depends on `serde` and `serde_json` alone, so no cycle arises.

## 2026-12-25: `zc-cua` depends on `zc-json` and `zc-libs`

`crates/zc-cua/Cargo.toml` gains the path dependencies `zc-json = { path = "../zc-json" }` and `zc-libs = { path = "../zc-libs" }` (`ledger/tools/manifests.sh` gains the same two edges, and `Cargo.lock` gains the lines `"zc-json",` and `"zc-libs",` in the entry of `zc-cua`). No package is added: the lock holds 114 packages as before.

Why: three functions of `packages/zcode-cua/broker.js` are named as not ported in the header of `crates/zc-cua/src/broker.rs`. `mintBrokerSocketPath` (lines 47 to 50) and `resolveBrokerSocketPath` (52 to 57) use node's `os.tmpdir` and `path.join`, whose ports stand in `zc-libs`; `serializeResponse` (78 to 80) is `JSON.stringify`, whose port stands in `zc-json`. Their rows are recorded already (`lanes/t26/cua_helper_probe.out`, the kinds `socket` and `response`). A second copy of those functions inside `zc-cua`, or functions handed in as arguments by every caller, were the alternatives and were not taken. `zc-libs` rests on `zc-rt`, `zc-regex` and `zc-json`, and `zc-json` on `serde` and `serde_json` alone, so no cycle arises.

## 2026-12-29: a path segment below the workspace's own roots is a module of the port

The owner ordered it on 2026-12-29 ("Finish the guard wall"); it was open since 2026-12-22.

What stood in the way: the port's module of `tui.tsx` and fifteen files of the command line that are named after the original's files (`tui_command.rs`, `tui_runtime_loader.rs` and others) carry the name of a banned crate. Rule A of the hook, `BAN_RS` of the pre-commit hook and step 5 of the gate refused every path through them, for everyone, so the ported interface could not be reached from any other file: `crates/zc-tui/src/index.rs` could not export its own entry, and those fifteen files could not be ported.

The change, the same rule on the three layers:

- `hook/rustport-guard.c`: `has_token` passes over the names `tui` and `tui_...` in front of two colons where `below_own_root` says that the segment lies below one of the workspace's own roots. It walks left over `segment::` pairs to the first segment of the path, which must be `crate`, `self`, `super`, `polybius`, `xksm` or a name of the form `zc_[a-z0-9_]+`, and which must stand free (a path that begins with two colons, or whose first segment hangs on a colon, is refused as before).
- `git-hooks/pre-commit` and `gate.sh`: `OWN_SED`, a loop of sed, takes the name of such a segment out of a line before `BAN_RS` is asked.

What does not move: the banned crate at the start of a path (the selftest cases `use ` + the crate's name + `backend`, the same behind two leading colons, behind an outside root, behind an outside root with a workspace-like segment, as the first segment inside a brace group, with a suffix as in `tui_textarea`), the other banned names in every form (`ratatui`, `crossterm`, `termion`, `termwiz`, `termina`, `cursive`, also as a segment below an own root), the manifests and the lock (`BAN_TOML`, the allow list against `Cargo.lock`, the closed vendor directory, offline cargo, the build's lock check). An outside crate cannot carry one of the own root names, because the lock check lets no outside crate into the build.

A rule for whoever writes Rust here: a path through such a module starts at `crate`, `self`, `super` or a workspace crate, also inside a `use` group; the bare module name in front of two colons is refused, even where a `use` brought it into scope.

Checks: the hook's selftest has 65 cases (51 before, 14 new: 4 that must pass, 10 that must be refused), 0 failed, under `tcc -Wall -Werror` and under `gcc -Wall -Wextra -Werror`. Six hook inputs in the tool's own JSON form through the old and the new binary: the own module path written into a Rust file is refused by the old one and allowed by the new one; the banned crate at a path start, an outside root, a banned crate with a suffix and a lane's write to a guard file are refused by both. The sed rule and `BAN_RS` together on 20 sample lines: 7 pass, 13 are refused, as wanted. The installed binary and the installed pre-commit hook were replaced and the manifest was pinned again with `guard/gate.sh --pin`; the binary that stood before is kept beside the manifest.
