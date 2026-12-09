# Lane t10, fifth brief (2026-12-08): the unwrapping, second half

Read first, in this order: `lanes/t10/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t10/BRIEF-4.md` (the method of the unwrapping and the order: it binds
you), `lanes/t10/STATUS.md` whole (four runs; the signatures that compile, the wrong guesses
already found, the next file), `lanes/t10/REQUESTS.md`, the tops of `lanes/t5/STATUS.md`,
`lanes/t11/STATUS.md`, `lanes/t7/STATUS.md`, `lanes/t8/STATUS.md` and `lanes/t6/STATUS.md`
(re-read them before every unwrap), then this file. Bind the lane with `./x claim t10`.

## State you start from

- Commit 7217f07: of 29 files, 13 are done, 4 are done except gated items, `context_usage.rs`
  is unwrapped for its first group, 11 are still wrapped and never compiled: `model`,
  `sample_model`, `turn_tool_warnings`, `turn_model_step`, `turn_model_step_usage`,
  `streaming_tool_coordinator`, `streaming_recovery`, `tool_result_settlement`, `tools`,
  `turn_tools`, `model_streaming_event`. The lane has 12 live tests.
- Landed for you: `ThrownError.context: Option<Box<Map<String, Value>>>` (commit 1147d67:
  `streaming_recovery.rs` writes `Some(Box::new(map))`); lane t5's commit 1317fcf (the shared
  event list, the optional `selection_scope`, `should_stream_model_text`). Being written now:
  `has_assistant_reasoning_content` (lane t11, your R-T10-8), `create_mcp_tool_display` (lane
  t7), `resolve_tool_search_mode` (lane t8, which un-gates lane t5's `get_tools`).

## Work, in the order of BRIEF-4, from where the last run stopped

1. `context_usage.rs` groups 2 and 3.
2. `model_streaming_event.rs` and the gated constructor of `model_streaming_event_queue.rs`;
   `turn_tool_warnings`, `turn_model_step_usage`, `tool_result_settlement`.
3. `streaming_recovery`, `streaming_tool_coordinator`, `tools`, `turn_tools`.
4. `model`, `sample_model`, then `turn_model_step` in groups, as far as the callees allow.
5. Tests with every file, as BRIEF-4 says. Un-gate what waits on functions that have landed.

## Report format

As BRIEF-4.
