# Lane t10, third brief (2026-12-08): the model step written whole, with two corrections

Read first, in this order: `lanes/t10/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t10/STATUS.md` whole (the record of two runs: what compiles, what is
wrapped, every `WAITS ON`, which type paths in the wrapped files are guesses),
`lanes/t10/REQUESTS.md`, the tops of `lanes/t5/STATUS.md`, `lanes/t11/STATUS.md` and
`lanes/t6/STATUS.md` (what compiles there today), then this file. `lanes/t10/BRIEF-2.md` is
superseded by this file. Bind the lane with `./x claim t10` before the first edit; builds use
`ZC_LANE=t10`.

## State you start from

- Commit 447ccc7. Of 27 files: 4 done (`runtime_model`, `model_token_limits`,
  `model_runtime_headers`, `model_status`), 1 done except one gated item (`turn_model`), 10
  written and wrapped, never compiled (`turn_step_finish`, `tool_part_metadata`,
  `turn_tool_visibility`, `cancelled_stream_persistence`, `turn_nested_model_usage`,
  `turn_tool_usage`, `tool_part_persistence`, `model`, `sample_model`, `turn_tool_warnings`).
- NOT WRITTEN, 2,845 lines of the original: `turn_model_step` (884),
  `streaming_tool_coordinator` (426), `streaming_recovery` (370), `tools` (306), `turn_tools`
  (298), `tool_result_settlement` (289), `turn_model_step_usage` (201),
  `streaming_tool_synthetic_result` (71).
- Two files are NEW on this lane (29 in your list): `context_usage.rs` (421 lines of the
  original, a one-line skeleton) and `context_usage_log_compact.rs` (107): `model.rs` calls
  three functions of the first.
- Two corrections your predecessor found, both accepted: (1) `emitModelSelected` is defined
  in the original's `steering.ts`, so it is lane t11's (`steering::emit_model_selected`,
  request R-T10-4; lane t11 is writing that file now): the gate of
  `turn_model::apply_submission_execution_state` waits on it, not on `model.rs`. (2)
  `model.rs` cannot be unwrapped before its callees compile: the context-usage functions
  (yours now), `create_model_streaming_event_queue` (yours, item 1), `should_stream_model_text`
  (lane t5, wrapped) and the shared event list of R-T10-5 (lane t5, running, takes it with
  R-T10-3).
- Running beside you: lane t11 (`steering.rs` and `turn.rs` whole: it calls your functions)
  and lane t5 (context, the constructor's callees, your requests R-T10-1/2/3/5 first).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. THE LARGEST FILE FIRST, while your context is fresh: `turn_model_step.rs`, written WHOLE in
   one pass and wrapped. Read the original in parts of 300 to 400 lines and write as you read;
   do not survey first. Every function, every branch, the original's order, the promise rule
   on every await.
2. The other unwritten files in bulk and wrapped: `streaming_tool_coordinator`,
   `streaming_recovery`, `tool_result_settlement`, `tools`, `turn_tools`,
   `turn_model_step_usage`, `streaming_tool_synthetic_result`, `context_usage`,
   `context_usage_log_compact`.
3. `model_streaming_event.rs` (wrapped by lane t5; its callee `append_event` compiles) and the
   gated constructor of `model_streaming_event_queue.rs`: unwrap both.
4. Unwrap, callee first, one file at a time, a large file in groups: the leaves first
   (`tool_part_metadata`, `turn_tool_visibility`, `turn_step_finish`,
   `turn_nested_model_usage`, `turn_tool_usage`, `tool_part_persistence`,
   `cancelled_stream_persistence`, `streaming_tool_synthetic_result`, `context_usage`), then
   upward. What calls a function that does not compile yet is gated in place with
   `WAITS ON: <path>`. The paths and signatures of what compiles at the top of STATUS.md.
5. Tests as the first brief says: a pure function live, a function over the runtime inside
   `#[cfg(any())]` with `WAITS ON: AgentRuntime::new`, every value pinned by a probe today.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item.

## Report format

As the first brief. Say first how many of the 29 files are done, done except gated items,
wrapped, and not written, and whether `turn_model_step.rs` is written whole.
