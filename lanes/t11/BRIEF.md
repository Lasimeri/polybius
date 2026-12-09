# Lane t11, first brief (2026-12-07): the turn, the command queue, steering

Lane t11 is new. It was cut out of lane t5 (the runtime object) today, because lane t5 held 61
unwritten files with 13,908 lines of the original and one agent at a time could not carry them.
You port, one to one, the files of `apps/zcode-cli/packages/core/src/runtime/methods/` that
admit a prompt, queue and drain runtime commands, run the turn and its loop, stop it, and
steer it.

Read first, in this order: `docs/PORTING.md`; `lanes/COMMON-RULES-T2-T3.md`, its last section
"How to work" whole (write in bulk, keep unchecked files wrapped, unwrap in groups);
`lanes/RUNTIME-CYCLE-2026-12-07.md` whole (in-place gating; the ruling: a runtime method is
called as the callee file's free function with `runtime: &AgentRuntime` first, never through a
trait); `lanes/t5/BRIEF.md` (what one to one means: it binds you); of `lanes/t5/STATUS.md` the
top section (the free functions that compile today, with signatures), section 1 (the shape of
the runtime object), section 2 (THE PROMISE RULE: one lock around the state, every stretch
between two awaits one critical section, every await with the lock released; it binds every
line you write) and section 6; `crates/zc-core/src/runtime/command_queue.rs` (done, lane t5:
the queue's data side); the trait files `crates/zc-core/src/runtime/internal_methods.rs` and
`internal_turn_methods.rs` only where you need a signature (grep the method name: each free
function has exactly the trait method's parameters and return type); then this file.
Bind the lane with `./x claim t11` before the first edit; builds use `ZC_LANE=t11`.

## Your files (20, `guard-manifest/lanes/t11.files`), all in `runtime/methods/`

Skeletons (TypeScript lines in brackets): `steering` (1,445; the Rust file holds a header that
names what it waits on), `turn` (1,155), `runtime_command_queue` (497),
`turn_execution_fallback` (292), `turn_loop` (277), `control_only_turn` (259), `turn_stop`
(237), `browser_turn_screenshot` (209), `prompt_admission` (167), `hooks` (160),
`runtime_reminder_persistence` (120), `microcompact` (116), `runtime_command_active_loop`
(90), `target_continuation_loop` (86), `goal_state_reminder` (79), `runtime_command_submit`
(75), `turn_guide_drain` (66), `interaction_auto_resolution` (29). Done by lane t5:
`runtime_command_generation.rs`. Inherited from the screen's lane: `turn_output_token_
continuation.rs` holds working code that the installed program's screen calls: that code, its
signatures and its tests stay exactly as they are; you ADD the original's function over the
runtime beside it (an inner module `on_runtime`, as `methods/config.rs` does), reaching the
existing core, and `./x mine -p polybius` shows 0 errors afterwards.

## What exists around you

- `&AgentRuntime` is a real type (`crate::runtime::agent_runtime::AgentRuntime`, `lock()`); it
  cannot be constructed yet (the constructor waits on the whole cycle, YOUR queue and steering
  included), so a function over the runtime gets its test written NOW inside `#[cfg(any())]`
  beside the code with `WAITS ON: AgentRuntime::new`, its expected values pinned by a probe of
  the original today. A pure function gets a live test.
- Compiling callees: `append_event`, `create_event`, `persist_message`, `persist_part`,
  `stop_background_task`, the configuration functions of `config::on_runtime`,
  `is_stale_branch_runtime_command` (lane t5, top of `lanes/t5/STATUS.md`); the helpers of
  `runtime/helpers/` (`turn_errors`, `conversation`: lane t6, top of `lanes/t6/STATUS.md`).
- Beside you: lane t10 writes the model and the model step of a turn (`create_runtime_model`,
  `persist_runtime_model_selection`, `run_turn_model_step`, the tool settlement): most of your
  turn files call it. Its compiling functions will stand at the top of `lanes/t10/STATUS.md`.
  Lane t7 writes the tool executor (called through the trait `ToolExecutor`).
- Two functions of yours stand on the path to the runtime's constructor: lane t5's
  `enqueue_background_task_notification` waits on `runtime_command_queue::
  enqueue_runtime_command`, and lane t6's `initialize_runtime_tooling` waits on
  `steering::steer_turn`.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The command queue first: `runtime_command_queue.rs`, `runtime_command_submit.rs`,
   `runtime_command_active_loop.rs`, `prompt_admission.rs`. `enqueue_runtime_command` compiles
   as early as its callees allow; where its drain calls the turn (`turn.rs`, not written yet),
   the calling function is gated in place with `WAITS ON:` and everything else compiles.
   Paths and signatures at the top of `lanes/t11/STATUS.md` the moment they compile.
2. Then the WHOLE remaining lane in bulk, every file wrapped in
   `#[cfg(any())] mod unverified { ... }`: `hooks`, `turn_guide_drain`, `turn_stop`,
   `interaction_auto_resolution`, `goal_state_reminder`, `runtime_reminder_persistence`,
   `microcompact`, `target_continuation_loop`, `browser_turn_screenshot`,
   `turn_execution_fallback`, `control_only_turn`, `turn_loop`, `turn`, `steering`. Write as
   many as your context allows before you compile anything of them; `turn` and `steering` are
   the two largest files of the runtime, read them in parts.
3. Unwrap one file at a time, callee first, a large file in groups: zero diagnostics, clippy,
   fmt, tests. A call into a file that does not compile yet (yours, lane t10's or lane t5's)
   gates the calling function in place with `WAITS ON: <path of the free function>`.

Create `lanes/t11/STATUS.md` with the Write tool at your first finished file: at the top the
free functions that compile (path and signature, one line each), then one line per file
(done with its test count; done except gated items; written and still wrapped; not written),
then the places where one to one could not be kept. Requests go to `lanes/t11/REQUESTS.md`.

## Rules

Those of `lanes/t5/BRIEF.md`:
only your files (`guard-manifest/lanes/t11.files`) and `lanes/t11/`; no new file under
`crates/`, no new dependency, no manifest change; no `todo!()` or placeholder in a done file;
every expected value pinned by the original (`./x js <probe>`, run from `lanes/t11/scratch`,
probes live in `lanes/t11/`); scratch only, no machine path in a test, nothing under the
user's home; no agent id, session id or request id in any file; no non-ASCII character in a
Rust file; every build through `./x`; never dump a large file or a long build log into your
context; a wrapped file is formatted (`./x fmt-mine`); every edit sequence is brace-balanced
and re-read before a build (the Edit tool drops a trailing space of a replacement); no commit,
no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
crate, no change to build settings. The crate compiles when you stop.

## Report format

Per file its state as in STATUS.md. Whether `enqueue_runtime_command` and `steer_turn` compile.
Every place where one to one could not be kept and why, requests. Exact numbers, and the
counts of your last `./x test -p zc-core --lib runtime::` run.
