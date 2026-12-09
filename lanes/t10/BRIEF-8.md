# Lane t10, eighth brief (2026-12-08): the model step itself

Read first: `lanes/t10/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15), the top section of `lanes/t10/STATUS.md` (the seventh run's end
summary and its list of fixes already known for this file), the top section of
`lanes/t5/STATUS.md`, then this file. Bind the lane with `./x claim t10` before the first
edit; builds use `ZC_LANE=t10`.

## State you start from

The seventh run's commit: 29 of the lane's 30 files are done. ONE file is left:
`runtime/methods/turn_model_step.rs`. Its group 1 compiles (module `types`:
`ModelStepResult`, `RunModelBackedTurnStepOptions`, `step_finish_reason_of`); the rest stands
inside `#[cfg(any())] mod unverified`: `run_model_backed_turn_step`,
`run_model_backed_turn_step_impl`, `handle_model_request_failure`,
`recover_model_step_after_context_exceeded`. Every callee inside the lane compiles
(`run_model_text_request`, `execute_tool_calls_for_model_step`, the streaming tool
coordinator, `record_main_turn_model_usage`, `settle_tool_results`, the streaming recovery).
Lane t11's whole turn loop waits on `run_model_backed_turn_step`.

## Work. This file and nothing else until it compiles.

1. Unwrap the remaining groups, callee first: `recover_model_step_after_context_exceeded`,
   `handle_model_request_failure`, `run_model_backed_turn_step_impl`,
   `run_model_backed_turn_step`. The fixes your predecessor already listed: the call
   `reactive_compact_after_context_exceeded(runtime, &RuntimeError, trace, events, abort,
   &mut ReactiveCompactLoopContext)` (the trait's shape) is gated IN PLACE in the smallest
   function that can carry it, with `WAITS ON: crate::runtime::methods::compact::
   reactive_compact_after_context_exceeded` (lane t5; it waits on the active compaction);
   the import path `context::on_runtime::` is `context::`; the time call is
   `SystemClock::new().wall_ms()`; turn machine calls need `.map_err(..)?`.
   If the gated compaction call forces its caller to be gated too, keep the gate as small as
   the original's control flow allows and say in the report exactly which functions compile.
2. The path and signature of `run_model_backed_turn_step` at the TOP of
   `lanes/t10/STATUS.md` the moment it compiles (or the exact gate that still holds it).
3. Tests: what is pure in the file gets a live test pinned by a probe of the original; a
   function over the runtime gets its test inside `#[cfg(any())]` with
   `WAITS ON: AgentRuntime::new`.
4. If context remains: re-check every `WAITS ON` of the lane against the tree (grep the
   named path; un-gate what has landed), and list at the top of STATUS.md every gate that is
   left in the lane with its cause.

## Rules

Those of `lanes/t10/BRIEF.md`, unchanged. Only your files and `lanes/t10/`. A callee of
another lane that does not compile is never a reason to stop. Before you call something
missing, open the file and look. Every edit sequence is brace-balanced and re-read before a
build; keep the file compiling between groups; a build failure in a file of another lane is
retried twice before it is reported. Every path a probe writes lies under
`lanes/t10/scratch`. The crate compiles when you stop; every file you leave is formatted.

## Report format

First sentence: whether `run_model_backed_turn_step` compiles; if not, the one gate that
holds it. Then the count of gates left in the lane with their causes, deviations from one to
one and why, requests, and the counts of your last
`ZC_LANE=t10 ./x test -p zc-core --lib -- runtime:: model::` run.
