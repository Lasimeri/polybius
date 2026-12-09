# Lane t10, second brief (2026-12-07): the rest of the model step, then the unwrapping

Read first, in this order: `lanes/t10/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t10/STATUS.md` whole (your predecessor's record: what compiles, what is
wrapped, which type paths in the wrapped files are guesses), `lanes/t10/REQUESTS.md`, then
this file. Bind the lane with `./x claim t10` before the first edit; builds use `ZC_LANE=t10`.

## State you start from

- Commit 471a36b: `create_runtime_model` and `persist_runtime_model_selection` compile;
  `runtime_model.rs`, `model_token_limits.rs`, `model_runtime_headers.rs`, `model_status.rs`
  are done; `turn_model.rs` is done except `apply_submission_execution_state` (waits on
  `model::emit_model_selected`, your own unwritten `model.rs`). 204 tests of `runtime::`.
- Written and wrapped, never compiled (7): `turn_step_finish`, `tool_part_metadata`,
  `turn_tool_visibility`, `cancelled_stream_persistence`, `turn_nested_model_usage`,
  `turn_tool_usage`, `tool_part_persistence`.
- Not written (11, TypeScript lines): `turn_model_step` (884), `model` (520),
  `streaming_tool_coordinator` (426), `streaming_recovery` (370), `tools` (306), `turn_tools`
  (298), `tool_result_settlement` (289), `turn_model_step_usage` (201), `sample_model` (125),
  `turn_tool_warnings` (82), `streaming_tool_synthetic_result` (71).
- Your three requests to lane t5 (R-T10-1 the state delete in `Drop`, R-T10-2 the optional
  `selection_scope`, R-T10-3 the shared events list of `create_model_status_sink`) are
  accepted; lane t5 has no agent at this moment and gets them in its next brief. Until its
  STATUS.md says they compiled, write against the shapes you asked for and gate in place what
  needs them (`WAITS ON: R-T10-2` and so on).
- Beside you: lane t11 (the turn, the command queue, steering: it calls YOUR functions; keep
  the top of your STATUS.md current) and lane t7 (the call runner and the executor's trait
  impl; you call the executor through the trait `ToolExecutor`).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `model.rs` first (`emit_model_selected` un-gates `apply_submission_execution_state`), then
   unwrap it and that one function.
2. The other ten unwritten files in bulk, each wrapped, as many as your context allows before
   you compile any of them: `sample_model`, `turn_tool_warnings`,
   `streaming_tool_synthetic_result`, `turn_model_step_usage`, `tool_result_settlement`,
   `streaming_recovery`, `streaming_tool_coordinator`, `tools`, `turn_tools`,
   `turn_model_step` (the largest: read it in parts, write it whole).
3. Unwrap, callee first, one file at a time, a large file in groups: the seven your
   predecessor wrapped first (they are leaves), then yours. Tests as the first brief says: a
   pure function live, a function over the runtime inside `#[cfg(any())]` with
   `WAITS ON: AgentRuntime::new`, every value pinned by a probe today.
4. `model_streaming_event.rs` and the gated constructor of `model_streaming_event_queue.rs`.

A callee of another lane that does not compile is never a reason to stop: gate the calling
function in place with `WAITS ON:`, write the request, and take the next item.

## Report format

As the first brief. Say first how many of the 27 files are done, done except gated items,
wrapped, and not written.
