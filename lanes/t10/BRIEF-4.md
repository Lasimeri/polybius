# Lane t10, fourth brief (2026-12-08): the unwrapping

Read first, in this order: `lanes/t10/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t10/STATUS.md` whole (the record of three runs; above all the list
"wrong guesses in the wrapped files" and the next leaf to unwrap), `lanes/t10/REQUESTS.md`,
the tops of `lanes/t5/STATUS.md`, `lanes/t11/STATUS.md`, `lanes/t6/STATUS.md` and
`lanes/t7/STATUS.md` (what compiles there TODAY: re-read them before every unwrap, much has
landed), then this file. Bind the lane with `./x claim t10` before the first edit; builds use
`ZC_LANE=t10`.

## State you start from

- Commit f14e7b8: all 29 files of the lane are written (9,386 Rust lines). 6 are done
  (`runtime_model`, `model_token_limits`, `model_runtime_headers`, `model_status`,
  `context_usage_log_compact`, `streaming_tool_synthetic_result`), `turn_model` is done except
  one gated function, 19 hold a `mod unverified` wrapper and have NEVER BEEN COMPILED, among
  them `turn_model_step.rs` (1,337 Rust lines, the heart of a turn).
- Landed for you: `steering::emit_model_selected` compiles (lane t11, commit e9b1af8; its
  signature is at the top of `lanes/t11/STATUS.md`): un-gate
  `turn_model::apply_submission_execution_state`. `helpers::turn_errors::error_record` is
  `pub(crate)` now (your request R-T10-6). R-T10-7 (`ThrownError.context`) and R-T10-1/2/3/5
  are with lane t5, which is running: its STATUS top says which compiled.
- This run writes no new file. It turns never-compiled text into checked code, one file at a
  time. Expect many small errors per file (your predecessors guessed type paths); the list in
  STATUS.md names the known ones (`zc_rt::SystemClock::new().wall_ms()` with the `Clock` trait
  in scope; `ModelMessageContent` is in `zc_contracts::model::index`; `ToolExecutionResult`
  and `ToolExecutionError` have no `Default`; `RegularTurnLoopState.model` is not optional).

## Work, in this order. Stop and report at a finished file when your context has grown large.

Unwrap ONE file at a time, callee first; a large file in groups (types first, then functions
callee first); zero diagnostics, clippy, fmt, its tests, STATUS.md, then the next. What calls a
function of another lane that does not compile yet is gated in place with `WAITS ON: <path>`.

1. The leaves: `tool_part_metadata`, `turn_tool_visibility`, `turn_step_finish`,
   `turn_nested_model_usage`, `turn_tool_usage`, `tool_part_persistence`,
   `cancelled_stream_persistence`, `context_usage`.
2. `model_streaming_event.rs` and the gated constructor of `model_streaming_event_queue.rs`;
   `turn_tool_warnings`, `turn_model_step_usage`, `tool_result_settlement`.
3. `streaming_recovery`, `streaming_tool_coordinator`, `tools`, `turn_tools`.
4. `model`, `sample_model`, then `turn_model_step` in groups, as far as the callees allow.
5. Tests with every file: a pure function gets a live test pinned by a probe of the original
   today; a function over the runtime gets its test inside `#[cfg(any())]` with
   `WAITS ON: AgentRuntime::new`. The lane has 9,386 lines and about a dozen tests: the tests
   are owed, write them as you unwrap, not afterwards.

Keep the top of STATUS.md current after every file: the free functions that compile, path and
signature, one line each. Lane t11's turn files are written against guessed paths of yours and
will be corrected from that list.

A callee of another lane that does not compile is never a reason to stop: gate the calling
function in place, write the request, take the next file. Before you call something missing,
open the file and look.

## Report format

As the first brief. Say first how many of the 29 files are done, done except gated items, and
still wrapped; how many tests the lane has; and which functions of `turn_model_step.rs`
compile.
