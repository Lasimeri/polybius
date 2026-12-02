# Lane t6, first brief (2026-12-02): the runtime's helpers, ported one to one

Read first, in this order: `docs/PORTING.md` (binding: one TypeScript file, one Rust file; the
name rules), `docs/FOUNDATIONS.md`, `lanes/COMMON-RULES-T2-T3.md` (above all its last section,
"How to work"), `lanes/t5/BRIEF.md` (the lane this one was split from: what one to one means,
what exists and is not yours), then this file. Bind the lane with `./x claim t6` before the
first edit; builds use `ZC_LANE=t6`.

## What this lane is

The original's runtime object is ported one to one by lane t5 (`crates/zc-core/src/runtime/`,
the turn loop). Its helpers are split off so that two agents work at once: the 48 files of
`packages/core/src/runtime/helpers/` of the reference tree that are still one-line skeletons in
`crates/zc-core/src/runtime/helpers/` (7,006 TypeScript lines) are yours
(`guard-manifest/lanes/t6.files`). They are leaves: functions the turn loop calls. Ten helper
files already hold code and belong to lanes t2 and t3; do not touch them.

One to one: every exported and internal item of a TypeScript file becomes an item of the same
name (PORTING.md name rules) in the Rust file the ledger names, in the file's order, with the
same control flow and the same texts. No redesign, no merging of files.

## Work for this agent. Stop and report when your context has grown large, at a finished file.

Port the 48 files, leaves first. Suggested order: the files without imports from the runtime's
own types first (`data`, `project`, `index`, `gen_ui_output`, `attachment_*`, `media_*`,
`conversation*`, `tool_result*`, `model_errors`, `provider_business_error`, `turn_errors`,
`model_anomaly`, `model_tool_call_validation`, `tool_allowlist`, `commands`,
`streaming_tool_ledger`, `context_usage_breakdown`, `turn_file_changes`), then the ones that
need the runtime's types (`steering`, `runtime_tools`, `provider_request_messages`,
`runtime_provider_request_messages`, `provider_mid_conversation_system`,
`provider_entry_origins`, `project_memory*`, `child_client_ports`, `permission_*`,
`persisted_remote_session_path_repair`, `compact_media`, `official_cua_media`).

- Method (the user's order): write in bulk, then check each file. Write whole files in one pass,
  ten or more files per batch; then compile and check EACH file on its own
  (`ZC_LANE=t6 ./x mine -p zc-core`, the diagnostics of one file path at a time, then
  `./x clippy-mine`, `./x fmt-mine`, then its tests) and fix it to zero before the next. A file
  is done only then. `lanes/t6/STATUS.md` lists every file as `written, not compiled` or `done`.
- Tests: the pure-logic tests of the original for a file (`packages/core/tests/` and
  `src/**/__tests__`: find them by the helper's function names) are ported into the file's
  `#[cfg(test)] mod tests`. Where the original has none, pin a handful of input and output pairs
  with a probe (`./x js <probe>`, probes under `lanes/t6/`, working directory under
  `lanes/t6/scratch`).
- A helper that needs a type or function of the runtime that lane t5 has not written yet (its
  files `types.rs`, `deps.rs`, `internal.rs`, `agent_runtime.rs` are being written now): do not
  write that file of lane t5 and do not invent a stand-in type in your file. Port the helpers
  that do not need it first; for the rest, look at the state of lane t5's file at that moment,
  and where the item is still missing, leave the helper for your successor and say so in
  STATUS.md with the exact missing item.
- A helper that the original marks as depending on a feature the port dropped (Z.ai account
  code) is listed in STATUS.md with its reason and not ported.

## Rules

- Only your files (`guard-manifest/lanes/t6.files`) and `lanes/t6/`. No new file, no new
  dependency, no manifest change: requests go into `lanes/t6/REQUESTS.md`. `mod.rs` files are
  generated and not yours.
- Other agents write other lanes' files at the same time (lane t5 in the same crate). If one of
  their files does not compile at some moment, wait a minute and retry; do not fix it. Read your
  own diagnostics by file path.
- Your context is finite; agents stop after 300,000 to 450,000 tokens. Read source in parts,
  never dump a long build log into your context, write `lanes/t6/STATUS.md` after every batch.
- Run every build through `./x` (never a plain `cargo`).
- No test or probe reads real data of the user: scratch directories only; no machine path in a
  test; nothing of yours reads or writes `~/.zcodium`, `~/.zcode` or `~/.claude`.
- Never write an agent id, a session id or a request id into any file of the repository. No
  non-ASCII character in a Rust file: where the original's text holds one, write a Rust escape.
- No commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
  terminal-UI crate, no change to build settings.

## Report format

Per file: done with its test count, written but not compiled, or not ported with the reason.
Totals, every place where one to one could not be kept and why, requests. Exact numbers.
