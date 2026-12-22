# Lane x1: crates/xksm to XKS-Memory 68b3e11 (v1.0.0 + 1, schema 5)

Worktree /path/to/polybius-dev/xksm-wt, branch xksm/update, wrapper ../xw.
Nothing is committed by this lane; the coordinator commits. STATE: steps 1 to 7 done.

## Done
1. Vendored: every .c/.h of `src/` and `include/xksm.h` at 68b3e11 except
   `src/storage/schema.c` (not in `add_library(xksm ...)`; removed with git rm). Brought in with
   `git archive 68b3e11 ... | tar -x`. No vendored file edited. Before: 35 C files, 7,613 lines
   (without layout.c). After: 57 files, 29,717 lines (23 new, 24 changed, 10 unchanged, 1 gone).
2. build.rs: the 39 sources of `add_library(xksm ...)` in CMake order + layout.c + glue.c;
   includes include, src/core, src/artichoke, src/scheduler; C17, -Wall -Wextra -Wpedantic
   -Wshadow -Wconversion -Wstrict-prototypes -Werror -pthread; links pthread and m. CMake has no
   per-file flags: SIMD code uses target attributes per function. Zero C warnings.
3. libsqlite3-sys removed from crates/xksm/Cargo.toml; `xw relock`: Cargo.lock loses one line
   (the dependency entry of xksm); libsqlite3-sys stays in the lock (rusqlite uses it).
4. ffi.rs for the 1.0.0 header; layout.c/layout.rs regenerated from one list (16 structs, 144
   entries). c/glue.c (crate-own): the internal calls of cli/harness.c the Rust side needs.
5. harness.rs: port of turn/context/recall/search/remember/sessions/stats of cli/harness.c.
   tests/against_the_cli.rs: 2 tests (13 turns in 4 sessions incl. code trace and a note, 11
   prompts with and without session/cwd, session files byte equal, ledger lines equal but time,
   MCP search/recall/sessions/stats equal; and 260 turns with a built word-vector table).
6. polybius: chat_memory (cwd to context, notice), chat.rs (notice row at start), chat_store
   strip_recall_block (new and old block), tests (store name, header line).
7. Old store: unit tests with a synthetic SQLite file and (XKSM_OLD_STORE_FILE) a real store
   made by the old core built from git HEAD into target/xksm-scratch/old: sha256 unchanged.

## Decisions
- Store: ROOT/.index/agents.art (directory), as the tool. ROOT/.index/agents.xksm (old SQLite
  store) is never opened or changed; the notice row shows while the new store holds no memory.
  On this machine ~/XKS-memories/.index holds agents.xksm (last written 12-05) and a live
  agents.art: polybius now writes into that live store, and no row shows there.
- Hot record cache fusion left out of context (fresh tool process: it adds nothing; a
  long-lived handle would add hits: measured 2 extra hits for "nothing that was ever said").
- No background `xksm login-build` spawn (the tool forks /proc/self/exe, here polybius);
  rebuilds wait for the next assistant turn.
- No xks-id daemon screening; no XKSM_D1_CHOICE classifier (opt-in); n-gram recall runs on the
  same handle, sequentially.

## Results (final run)
- xw test --workspace --no-fail-fast: 75 binaries, 4194 passed, 0 failed, 2 ignored.
- xw clippy --workspace --all-targets -- -D warnings: rc 0, no Rust warnings (cargo's
  unused-dependency manifest warnings of zc-allow and others are older than this lane).
- rustfmt --edition 2024 --check on every changed Rust file: clean.
