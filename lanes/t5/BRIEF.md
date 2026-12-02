# Lane t5, first brief (2026-12-02): the original's runtime object, ported one to one

Read first, in this order: `docs/PORTING.md` (binding: one TypeScript file, one Rust file; the
name rules; the threading and cancellation rules), `docs/FOUNDATIONS.md`,
`lanes/COMMON-RULES-T2-T3.md`, `lanes/RESUME-2026-11-30.md`, then this file. Bind the lane with
`./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## What this lane is

The original's agent loop lives in its runtime object: `packages/core/src/runtime/` of the
reference tree (`agent-runtime.ts`, `types.ts`, `deps.ts`, `internal*.ts`, `command-queue.ts`,
`execution-state.ts`, `methods/` with 106 files, `helpers/` with 58 files, `off-peak/`). The
Rust tree has one module per file under `crates/zc-core/src/runtime/`; 163 of them are still
one-line skeletons (about 35,000 TypeScript lines), and those 163 files are yours
(`guard-manifest/lanes/t5.files`). The order is the user's: the runtime object and the agent
loop are ported 1:1 from their original language to Rust.

One to one means: every exported and internal item of a TypeScript file becomes an item of the
same name (PORTING.md name rules) in the Rust file the ledger names, in the file's order, with
the same control flow, the same texts, the same event order and the same persistence order. No
redesign, no merging of files, no shortcut "because the screen does it differently". The chat
screen (`crates/polybius/src/chat_agent.rs` and its siblings) has its own turn loop: it is NOT
your reference and you do not touch it. The reference is the TypeScript.

## What exists and is not yours

- Other lanes ported pieces of the runtime as free functions over small host traits, because
  the runtime struct did not exist: lane t2 (`methods/compact_active.rs`,
  `methods/compact_summary_model_request.rs`, `helpers/compact_selection.rs`,
  `helpers/rewind.rs`, `methods/workspace_fork.rs`, the `runtime_task` files), lane t3
  (`methods/subagent.rs` in part, `helpers/subagent_selection.rs`,
  `helpers/runtime_reminders.rs`), lane t4 (`methods/config.rs`). Do not rewrite or duplicate
  them: the runtime struct implements their host traits and calls them. Where one of them
  blocks a 1:1 port, write a self-contained request into `lanes/t5/REQUESTS.md`.
- The contracts (`crates/zc-contracts`: ports, events, stored message shapes), the shared
  crates, the tool handlers already ported in zc-core, the permission service, the session
  store adapter. Read what you call; do not change it.
- The model adapters of the original (`adapters/model`) are not ported. Your tests drive the
  runtime through the model port of the contracts with a scripted implementation.

## Work for this agent. Stop and report after part 2, or earlier at a finished piece.

1. The map. Read the runtime's top-level files and `methods/index.ts` of the original and write
   into `lanes/t5/STATUS.md`: the shape of the runtime object (state, dependencies, the command
   queue, how a turn is started, run and ended, which files hold the turn loop); the dependency
   order of all 163 files; a plan in numbered parts of at most about 4,000 TypeScript lines
   each, the parts that make ONE TURN of the loop run first; and for every part the tests of
   the original that pin it (`packages/core/tests/runtime-*.test.ts`: tool loop 14,700 lines,
   compact 5,881, persistence 5,027, trace 1,762, model selection 1,627) or the probe you will
   write. State how the original's single-threaded promise flow maps onto the threads and
   channels of `zc-rt` under PORTING.md, once, as the rule every later part follows.
2. Part 1 of your plan, whole: the foundation the turn loop stands on (the runtime's types,
   dependencies, execution state, command queue, the runtime struct with its construction),
   each file complete (PORTING.md: no `todo!()`, no placeholder), its pure-logic tests of the
   original ported, and the values your tests expect pinned by running the original
   (`./x js <probe>`, probes under `lanes/t5/`, their working directory under
   `lanes/t5/scratch`).

## Rules

- Only your files (`guard-manifest/lanes/t5.files`) and `lanes/t5/`. No new file, no new
  dependency, no manifest change: requests go into `lanes/t5/REQUESTS.md` (a test file under
  `crates/zc-core/tests/` is created by the coordinator on request).
- Three other agents may write other lanes' files at the same time. If one of their files does
  not compile at some moment, wait a minute and retry; do not fix it.
- Your context is finite; agents on the other lanes stopped for it after 300,000 to 450,000
  tokens. Read files in parts, never dump a large file or a long build log into your context
  (`./x mine -p zc-core`, `./x test -p zc-core ... 2>&1 | tail`), write `lanes/t5/STATUS.md`
  after every finished file, stop at a finished piece. A successor must be able to go on from
  STATUS.md alone.
- Run every build through `./x` (never a plain `cargo`).
- No test or probe reads a real configuration, a real session database or a real credential:
  scratch directories only; no machine path in a test; a test that starts threads proves their
  end. The user runs this program with real data under the home directory: nothing of yours
  reads or writes `~/.zcodium`, `~/.zcode` or `~/.claude`.
- Never write an agent id, a session id or a request id into any file of the repository. No
  non-ASCII character in a Rust file: where the original's text holds one, write a Rust escape.
- No commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
  terminal-UI crate, no change to build settings.

## Report format

The map in short, what is ported and tested with measured test counts, what is not, every
place where one to one could not be kept and why, requests. Plain sentences, exact numbers.
