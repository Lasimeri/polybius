# Lane t2, ninth brief (2026-12-01): the database, third part (checkpoints, rewind, fork, result fields)

Read first, in this order: `lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`,
`lanes/t2/BRIEF-7.md`, the top two sections of `lanes/t2/STATUS.md` (briefs 8 and 7: what is
built, the inventory, what the original writes for rewind and fork, phases P10 and P11),
`lanes/t2/REQUESTS.md` (R17b, R20, R21), then this file. Bind the lane with `./x claim t2`
before the first edit.

## State you start from

- Commit e479d36 on wave/1 is verified (clippy with warnings denied 0 findings, 3,089 tests
  passed, 0 failed, 2 ignored). It holds, in `crates/polybius/src/chat_store.rs`: saved sessions,
  the usage tables, the input history, the shell entry, the notice ledger with `originMeta`,
  generated titles, subagent child sessions, the project settings, soft delete. R18b is applied
  by the coordinator: the field order of `UserMessageInfo` and `ToolPart` follows the original's
  rows and your byte-order test is switched on and passes.
- Not built, by your predecessor's report: rewind and fork (they need the workspace checkpoints
  the screen does not write), the store side of R17b, the ledger rows for queued prompts.
- The nine one-line skeleton files of zc-core for this are yours now (in
  `guard-manifest/lanes/t2.files`, 138 lines): `runtime/helpers/rewind.rs`,
  `runtime/methods/file_rewind.rs`, `rewind.rs`, `rewind_message.rs`, `session_fork.rs`,
  `stable_fork_boundary.rs`, `workspace_checkpoint_persistence.rs`, `workspace_checkpoints.rs`,
  `workspace_fork.rs`.
- The user has a real session database under the home directory and a running screen. Nothing of
  yours may touch the home directory's `.zcodium`.
- Lane t3 (another agent) wires the earlier store calls (R20) and a subagent tool in its files.

## Decisions on your predecessor's open points

- The `runtime_command_<n>` ids of the notice ledger: the original restarts the counter at 1 in
  every process and so overwrites old rows of the same id. Do NOT reproduce the overwrite: when
  the store opens, start the counter after the highest `<n>` already in the table. The ids keep
  the original's form. Recorded deviation.
- The per-project mode is stored for every mode, as the original does (the yolo switch included);
  start flags win.

## Work, in this order. Stop and report after part 2, or earlier at a finished piece.

1. Three small pieces: the counter decision above with a test over two opens of one scratch
   database; the store side of R17b (saving and restoring `serialization`, `display`,
   `read_file_state` and `perf` behind optional inputs, tested with stand-in values, with the
   exact shapes the original stores, pinned from the inventory database); the ledger rows for a
   queued prompt as a function lane t3's queue can call (admitted, promoted when it becomes a
   turn, discarded when it goes back into the input box or on resume).
2. Workspace checkpoints, then rewind and fork. Pin on the original with a probe (scratch HOME,
   a real file database and a scratch workspace with a few files that tools edit): what a
   checkpoint is (the entry rows, where the file snapshots are stored and in which form, when one
   is taken: per turn, per tool, per file), what `/rewind` lists and does (messages removed or
   marked, files restored, which rows change), what fork does (`session_fork`, `workspace_fork`,
   the stable boundary, the copied entries), the commands and their answers. Then port the nine
   files and build the store functions in `chat_store.rs`: taking a checkpoint at the places the
   original takes one (as calls the screen's tools and turn loop can make), listing checkpoints,
   rewinding a session (conversation and files), forking one. Tests on a scratch database and a
   scratch workspace beside the test executable, rows and file contents equal to the probe's.
   The screen's calls and commands go into `lanes/t2/REQUESTS.md` as R22, self-contained.
   If the checkpoint design holds a decision that changes what the screen does to the user's
   files (for example where snapshots are kept, or how much disk they may use), build nothing
   that writes outside the scratch area before reporting it: stop and report the design first.

## Rules that cost your predecessors time

- No test or probe opens the real data directory or the real database, and none writes into a
  real workspace: probes refuse to run unless HOME and the workspace are scratch directories
  under `lanes/t2/scratch`; tests use scratch directories beside the test executable. No machine
  path in a test.
- Your context is finite; two predecessors stopped half way through the database because of it.
  Read files in parts, never dump a table, a large file or a long build log into your context
  (count and sample), never print `bash_command_registry.json`, write `lanes/t2/STATUS.md` after
  every finished piece, and stop at a finished piece when your context has grown large.
- Never write an agent id, a session id or a request id into any file of the repository (mask
  them in probe output; a made-up placeholder id in a test is fine).
- Where the original's text holds an em dash or another non-ASCII character that must be
  reproduced, write it as an escape, never as the literal character.
- Only your files; what you need elsewhere goes into `lanes/t2/REQUESTS.md`. No commit, no push,
  no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
  new dependency, no change to build settings.

## Report format

What is built and tested with measured test counts, what is not and why, deviations from the
original with their reason, the decisions for the coordinator, the requests. Plain sentences,
exact numbers.
