# Lane t13, first brief (2026-12-08): the rewind and fork family of the runtime

Lane t13 is new: it takes nine files out of lane t5, which is the bottleneck of the cycle. It
ports, one to one, the original's rewind and session fork methods
(`apps/zcode-cli/packages/core/src/runtime/methods/`). `turn.rs` of lane t11 imports
`methods::rewind::execute_rewind_command` and the stable fork boundary and stays wrapped
until they compile.

Read first, in this order: `docs/PORTING.md`; `lanes/COMMON-RULES-T2-T3.md`, its last section
"How to work" whole (write in bulk, keep unchecked files wrapped, unwrap in groups);
`lanes/RUNTIME-CYCLE-2026-12-07.md` whole (in-place gating; the ruling R-T5-15: a runtime
method is called as the callee file's free function with `runtime: &AgentRuntime` first, never
through a trait); `lanes/t5/BRIEF.md` (what one to one means: it binds you); of
`lanes/t5/STATUS.md` the top two sections (the free functions that compile today), section 1
(the shape of the runtime object) and section 2 (THE PROMISE RULE: one lock around the state,
every stretch between two awaits one critical section, every await with the lock released; a
re-entrant `runtime.lock()` panics); then this file. Bind the lane with `./x claim t13` before
the first edit; builds use `ZC_LANE=t13`.

## Your files (9, `guard-manifest/lanes/t13.files`)

Six are near-empty (5 to 10 Rust lines; look at each first, it may hold a working re-export
the screen uses, which stays): `methods/rewind.rs` (original `rewind.ts`, 391 lines),
`methods/stable_fork_boundary.rs` (155), `methods/session_fork.rs` (1,498),
`methods/rewind_message.rs` (740), `methods/file_rewind.rs` (717),
`methods/workspace_checkpoints.rs` (357).
Three hold WORKING CODE the installed program's screen calls, with tests:
`helpers/rewind.rs` (317 Rust lines), `methods/workspace_checkpoint_persistence.rs` (499),
`methods/workspace_fork.rs` (196). THE RULE FOR THESE THREE: the existing code, its public
signatures and its tests stay exactly as they are and keep passing; you ADD the original's
runtime functions beside them in an inner module `on_runtime`, reaching the existing core
where the logic is the same, never a second copy. After every unwrap `./x mine -p polybius`
shows 0 errors.

## What exists around you

- `&AgentRuntime` is a real type; it cannot be constructed yet (the constructor waits on the
  whole cycle), so a function over the runtime gets its test written NOW inside
  `#[cfg(any())]` beside the code with `WAITS ON: AgentRuntime::new`, its expected values
  pinned by a probe of the original today (`./x js <probe>`; HOME and every path the probe
  writes under `lanes/t13/scratch`; `lanes/t5/runtime_tests_probe.ts` shows how a probe builds
  the original's runtime). A pure function gets a live test.
- Lanes t5 (the runtime struct, persistence, context, compact), t10 (the model step), t11 (the
  turn), t8 (blockers) work beside you in the same working tree. The tops of their STATUS.md
  files list what compiles. You call their files; you do not edit them.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `rewind.ts` FIRST and WHOLE (391 lines): `execute_rewind_command` with its helpers. Its
   path and signature at the TOP of `lanes/t13/STATUS.md` the moment it compiles.
2. `stable-fork-boundary.ts` (155), the same way.
3. Then in bulk, largest first, each written whole in one pass (read the original in parts of
   300 to 400 lines and write as you read; do not survey first), wrapped in
   `#[cfg(any())] mod unverified { ... }` while unchecked, then unwrapped callee first in
   groups: `session-fork.ts` (1,498), `rewind-message.ts` (740), `file-rewind.ts` (717),
   `workspace-checkpoints.ts` (357).

Create `lanes/t13/STATUS.md` with the Write tool at your first finished step: at the top the
free functions that compile (path and signature), then the state of each file, then the
places where one to one could not be kept. Requests go to `lanes/t13/REQUESTS.md`. An item
that cannot compile because a callee in another lane does not compile is gated IN PLACE with
`#[cfg(any())]` and `WAITS ON: <path>`; never a stand-in, never a placeholder body. A missing
callee is never a reason to stop or to leave a file unwritten. Before you call something
missing, open the file and look.

## Rules

Those of `lanes/t5/BRIEF.md`: only your files and `lanes/t13/`; no new file under `crates/`,
no new dependency, no manifest change; no `todo!()` in a done file; every expected value
pinned by the original; scratch only, no machine path in a test, nothing under the user's
home; no agent id, session id or request id in any file; no non-ASCII character in a Rust
file; every build through `./x`; never dump a large file or a long build log into your
context; every file you leave is formatted (`./x fmt-mine`); every edit sequence is
brace-balanced and re-read before a build; a build failure in a file of another lane is
retried twice before it is reported; where code settles a race on threads the loser is
cancelled before the result becomes visible, and a test never relies on thread start order;
no commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. The crate compiles when you stop.

## Report format

Whether `execute_rewind_command` compiles. Per file: done, done except gated items, written
and not compiled, not written. Every place where one to one could not be kept and why,
requests, and the counts of your last `ZC_LANE=t13 ./x test -p zc-core --lib runtime::` run.
