# Lane t7, first brief (2026-12-02): the tool executor and the hooks, ported one to one

Read first, in this order: `docs/PORTING.md`, `docs/FOUNDATIONS.md`,
`lanes/COMMON-RULES-T2-T3.md` (above all its last section, "How to work"), `lanes/t5/BRIEF.md`
(what one to one means), sections 1 to 5 of `lanes/t5/STATUS.md` (the map of the runtime and
its promise rule: one lock, every stretch between two awaits one critical section, every await
with the lock released), then this file. Bind the lane with `./x claim t7` before the first
edit; builds use `ZC_LANE=t7`.

## What this lane is

The original's runtime object (lane t5) constructs and calls the tool executor
(`packages/core/src/tool/executor/`) and the hook runner (`packages/core/src/hooks/`). Their
files that are still one-line skeletons are yours (`guard-manifest/lanes/t7.files`): 42 files,
6,393 TypeScript lines. Files of those directories that already hold code belong to lanes t2
and t3 (background tasks, result display and serialization, permission pieces): call them, do
not rewrite them. `tool/executor/types.rs`, `errors.rs`, `events.rs` and `hooks/types.rs` are
lane t5's (being written now): read them, port the files that need only them first.

One to one: every exported and internal item of a TypeScript file becomes an item of the same
name in the Rust file the ledger names, same order, same control flow, same texts.

## Work. Stop and report at a finished file when your context has grown large.

1. The executor: `utils`, `validation`, `display_text`, `timeout`, `telemetry` (types kept,
   behaviour not ported: PORTING.md section 7), `model_status_sink`, `approval_gate`, the
   permission files (`permission_request`, `permission_flow`, `permission_input_adjustments`,
   `permission_input_recheck`, `permission_responder_race`, `permission_rules_persistence`,
   `memory_file_permission`), `hook_flow`, `call_runner`, `batch_runner`, `impl_`, `executor`,
   then the workflow display files.
2. The hooks: `output`, `display_metadata`, `runner_helpers`, `session_mailbox`,
   `configured_runner_input`, `configured_runner_callback`, `configured_runner`, `runner`, the
   workspace hook files, `index`.

Method (the user's order): write the files of a step in bulk, each unchecked file wrapped in
`#[cfg(any())] mod unverified { ... }`; then unwrap ONE file at a time and bring it to zero
diagnostics, clippy, fmt and passing tests. Tests: the original's pure-logic tests of a file
ported into it; where there are none, input and output pairs pinned by a probe
(`./x js <probe>`, probes under `lanes/t7/`, working directory under `lanes/t7/scratch`).

## Rules

Only your files and `lanes/t7/`; no new file, no new dependency, no manifest change (requests
into `lanes/t7/REQUESTS.md`); no `todo!()` or placeholder in a done file; no stand-in for a type
another lane owns; scratch only, no machine path in a test, nothing under the user's home; no
agent id in any file; no non-ASCII character in a Rust file; every build through `./x`; no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. Other agents write the same crate: if a file of
theirs does not compile, wait a minute and retry; read your diagnostics by file path. Write
`lanes/t7/STATUS.md` after every batch.

## Report format

Per file: done with its test count, written and still wrapped, or not written with the exact
missing item. Every place where one to one could not be kept and why, requests. Exact numbers.
