# Lane t5, third brief (2026-12-07): the method files unwrap by free-function calls

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work": write in bulk, keep unchecked files wrapped, check each file),
`lanes/RUNTIME-CYCLE-2026-12-07.md` WHOLE (its last section is the coordinator's ruling on your
predecessor's request R-T5-15: option (b), five points; it binds you), `lanes/t5/BRIEF.md` (what
one to one means; its rules bind you), `lanes/t5/STATUS.md` (the top section, the file table of
section 0, the promise rule, the plan in ten parts, section 7 "fifth run" with its next steps;
read the rest only where you need it: the file has 691 lines), then this file. Bind the lane
with `./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

- Commit 5a69ddc: `runtime/internal.rs` and the `AgentRuntime` struct of
  `runtime/agent_runtime.rs` compile (`lock()`, `weak()`, `begin_shutdown`); the functions that
  use the lock alone are unwrapped; 230 tests of `runtime::` and `agent::` passed at the end of
  that run. Gated in place: `AgentRuntime::new`, `close_browser_session`, `impl Drop`, the
  field `memory_extraction_scheduler`.
- Wrapped behind the trait calls that the ruling now removes: `methods/events.rs`,
  `message_persistence.rs`, `timeline_persistence.rs`, `context.rs`, `context_refresh.rs`,
  `residency.rs`, `dynamic_workflow_blocked_reminder.rs`, `model_streaming_event.rs`,
  `session_mode_port.rs`; and single functions of `execution_state.rs`
  (`apply_runtime_execution_state`), `methods/background.rs` (6 functions),
  `methods/session_shell_environment.rs` (4 functions), `off_peak/turn.rs` (1 function),
  `methods/model_streaming_event_queue.rs` (its runtime-bound constructor).
- Running beside you: lane t7 (the tool executor up to `create_tool_executor`,
  `tool/executor/impl_.rs`) and lane t8 (`memory/extraction.rs` first: it gives the type your
  field `memory_extraction_scheduler` waits on). Lane t6 (`runtime/helpers/`) has no agent at
  this moment; `initialize_runtime_tooling` of `helpers/runtime_tools.rs` is written and gated.
  Read the top of `lanes/t6/STATUS.md`, `lanes/t7/STATUS.md` and `lanes/t8/STATUS.md` before you
  decide that something of theirs is missing: it may have landed while you worked.

## Work, in this order. Stop and report after part 2, or earlier at a finished file when your
## context has grown large (your predecessor used 408,000 tokens for one run).

1. The ruling, applied to what is written: in the wrapped method files and the gated functions
   above, turn every call of another runtime method into the free-function call, then unwrap
   ONE file at a time, callee first (start with `methods/events.rs`: `create_event`,
   `append_event` and what the other files and the other lanes call most; then
   `message_persistence`, `timeline_persistence`, `context`, `context_refresh`, `residency`,
   then the single gated functions). Zero diagnostics, clippy, fmt and passing tests per file.
   A function whose callee does not compile yet stays gated in place with
   `WAITS ON: <path of the free function>`.
   Tests: these functions need a runtime value. Until the constructor compiles (part 3), build
   the state they need the way the original's own unit tests of that file do; where the
   original tests the function only through a constructed runtime, write the test now inside
   `#[cfg(any())]` beside the code with `WAITS ON: AgentRuntime::new` and list the file as
   "compiles, test waits on the constructor". Never a stand-in runtime type.
2. Part 3 of your plan in bulk, each unchecked file wrapped, then unwrapped one at a time under
   the same ruling: the rest of `runtime_model`, `model`, `model_status`, `model_token_limits`,
   `model_runtime_headers`, `turn_model`, `turn_model_step`, `turn_model_step_usage`,
   `turn_step_finish` (line counts in section 7 of your STATUS.md).
3. When the three items the constructor waits on exist (`initialize_runtime_tooling`,
   `create_tool_executor`, the type of `memory_extraction_scheduler`): unwrap
   `AgentRuntime::new`, `impl Drop`, `close_browser_session`, then the test that constructs the
   runtime over fake ports and checks the state the original's constructor leaves (pinned by a
   probe of the original), then un-gate the tests of part 1 that waited on it. If they do not
   exist when you get here, say which one is missing and stop; do not write them yourself.

At the top of `lanes/t5/STATUS.md` keep, for lanes t6 and t7, the exact list of free functions
that compile (path and signature in one line each): they unwrap their callers from that list.

## Rules

Those of `lanes/t5/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t5.files`) and
`lanes/t5/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>`); scratch only, no
machine path in a test, nothing under the user's home; no agent id, session id or request id in
any file; no non-ASCII character in a Rust file; every build through `./x`; never dump a large
file or a long build log into your context (`./x mine`, `... 2>&1 | tail`); no commit, no push,
no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
change to build settings. Write `lanes/t5/STATUS.md` after every finished file.

## Report format

Per file: done with its test count, compiles with its test waiting on the constructor, written
and still wrapped, or not written with the exact missing item. Whether the runtime constructs.
Every place where one to one could not be kept and why, requests. Exact numbers.
