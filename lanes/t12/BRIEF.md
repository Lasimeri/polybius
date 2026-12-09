# Lane t12, first brief (2026-12-08): the subagent runner

Lane t12 is new. It ports, one to one, the original's subagent runner
(`apps/zcode-cli/packages/core/src/subagent/runner.ts`, 2,162 lines: the largest file of the
core package that has no Rust yet) and the two runtime method files that call it. The
runtime's constructor calls `create_default_subagent_port`, which builds a child runtime
through `createExploreSubagentPort` of that file: it is the last direct callee of the
constructor that is not written.

Read first, in this order: `docs/PORTING.md`; `lanes/COMMON-RULES-T2-T3.md`, its last section
"How to work" whole (write in bulk, keep unchecked files wrapped, unwrap in groups);
`lanes/RUNTIME-CYCLE-2026-12-07.md` whole (in-place gating; the ruling: a runtime method is
called as the callee file's free function with `runtime: &AgentRuntime` first, never through a
trait); `lanes/t5/BRIEF.md` (what one to one means: it binds you); of `lanes/t5/STATUS.md` the
top section (the free functions that compile today), section 1 (the shape of the runtime
object) and section 2 (THE PROMISE RULE: one lock around the state, every stretch between two
awaits one critical section, every await with the lock released); then this file. Bind the
lane with `./x claim t12` before the first edit; builds use `ZC_LANE=t12`.

## Your files (3, `guard-manifest/lanes/t12.files`)

- `crates/zc-core/src/subagent/runner.rs`: 290 Rust lines of WORKING CODE that the installed
  program's screen calls (the texts a `SendMessage` answer gives, among others), with tests.
- `crates/zc-core/src/runtime/methods/subagent.rs`: 344 Rust lines of the screen's code for
  the original's `methods/subagent.ts` (1,039 lines).
- `crates/zc-core/src/runtime/methods/subagent_messages.rs`: the screen's code plus an inner
  module `on_runtime` that lane t5 began (`persist_subagent_message_command`,
  `enqueue_subagent_message`, both gated).

THE RULE FOR ALL THREE: the screen's existing code, its public signatures and its tests stay
exactly as they are and keep passing. You ADD the original's functions beside them in an inner
module (`on_runtime`), reaching the existing core where the logic is the same, never a second
copy. After every unwrap: `./x mine -p polybius` shows 0 errors and the file's own tests pass.

## What exists around you

- `&AgentRuntime` is a real type; it cannot be constructed yet (the constructor waits on the
  whole cycle, this lane included), so a function over the runtime gets its test written NOW
  inside `#[cfg(any())]` beside the code with `WAITS ON: AgentRuntime::new`, its expected
  values pinned by a probe of the original today (`./x js <probe>` from `lanes/t12/scratch`;
  `lanes/t5/usage_probe.ts` shows how a probe imports the original). A pure function gets a
  live test.
- The other files of `crates/zc-core/src/subagent/` belong to lanes t3 (working screen code:
  `explore.rs`, `general_purpose.rs`, `context_builder.rs`, `definitions.rs`, `profile.rs`,
  `tool_policy.rs`, `system_prompt.rs`, `message_steering.rs`, ...) and t8 (small skeletons it
  is writing now: `borrowed_mcp_port`, `completion_notification`, `computer_use_policy`,
  `mcp_config`, `tool_event_mirror`, `persistent_memory_prompt`, `runtime_task_registry`).
  You call them; you do not edit them. What is missing there is a `WAITS ON` and a request.
- Beside you: lanes t5 (the runtime struct and constructor), t10 (the model step), t11 (the
  turn, the command queue, steering), t7 (the tool executor), t8 (blockers). The tops of their
  STATUS.md files list what compiles.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `runner.ts` FIRST and WHOLE, in one pass while your context is fresh: every function of the
   original in the original's order, written into the inner module `on_runtime` of
   `subagent/runner.rs`, the whole module wrapped (`#[cfg(any())]`). Read the original in
   parts of 300 to 400 lines and write as you read; do not survey first. Where the screen's
   code of the file already is the port of a function, the new one calls it.
2. `methods/subagent.ts` whole into `on_runtime` of `runtime/methods/subagent.rs`, wrapped:
   `create_default_subagent_port` first.
3. Unwrap, callee first, in groups; what calls a function that does not compile yet is gated
   in place with `WAITS ON: <path>`. `create_explore_subagent_port` and
   `create_default_subagent_port` are the two the constructor waits on: their paths and
   signatures at the top of `lanes/t12/STATUS.md` the moment they compile. Then the two gated
   functions of `subagent_messages.rs`.

Create `lanes/t12/STATUS.md` with the Write tool at your first finished step: at the top the
free functions that compile (path and signature), then the state of each file, then the places
where one to one could not be kept. Requests go to `lanes/t12/REQUESTS.md`. A callee of another
lane that does not compile is never a reason to stop or to leave a file unwritten. Before you
call something missing, open the file and look.

## Rules

Those of `lanes/t5/BRIEF.md`: only your files and `lanes/t12/`; no new file under `crates/`, no
new dependency, no manifest change; no `todo!()` or placeholder in a done file; every expected
value pinned by the original; scratch only, no machine path in a test, nothing under the
user's home; no agent id, session id or request id in any file; no non-ASCII character in a
Rust file; every build through `./x`; never dump a large file or a long build log into your
context; every file you leave is formatted (`./x fmt-mine`); every edit sequence is
brace-balanced and re-read before a build; where code settles a race on threads the loser is
cancelled before the result becomes visible, and a test never relies on thread start order; no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. The crate compiles when you stop.

## Report format

Whether `runner.ts` is written whole. Per file its state. Whether
`create_explore_subagent_port` and `create_default_subagent_port` compile. Every place where
one to one could not be kept and why, requests. Exact numbers, and the counts of your last
`./x test -p zc-core --lib subagent:: runtime::` run.
