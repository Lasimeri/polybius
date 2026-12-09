# Lane t7, sixth brief (2026-12-08): the call runner written whole, then the trait impl

Read first, in this order: `lanes/t7/BRIEF-4.md` whole (its reading order, the rule for the
inherited files and its rules bind you unchanged), `lanes/t7/STATUS.md` (the top; the file
table; your predecessor's SURVEY of what `call_runner.rs` calls and which Rust signatures do
not match: it read all 821 lines of the original for you), `lanes/t7/REQUESTS.md`, then this
file. `lanes/t7/BRIEF-5.md` is superseded by this file. Bind the lane with `./x claim t7`
before the first edit; builds use `ZC_LANE=t7`.

## State you start from

- Commit 02b4049: `embedded_search/shell.rs`, `embedded_search/capability.rs`,
  `tool/model_contract.rs` and the barrel `tool/index.rs` are done (3 tests);
  `tool/deferred_call.rs` is written, `resolve_deferred_tool_call` gated on the handler entry
  `deferred_tool_call_entry`. `call_runner.rs` is still a ONE-LINE SKELETON after three runs.
  Gated in `impl_.rs`: `execute`, `execute_batch`, `execute_schedule` and the
  `impl ToolExecutor for ToolExecutorImpl` block. The runtime tooling (lane t6) and the
  runtime's constructor (lane t5) wait on that block.
- The coordinator's answer to R-T7-11 and to the survey's other findings is ownership again.
  Two more files are yours (62 in your list): `tool/handlers/deferred_tool_call.rs` (a
  one-line skeleton, 56 lines in the original: write it whole; `deferred_tool_call_entry`
  un-gates `resolve_deferred_tool_call`) and `mcp/image_normalization.rs` (51 lines of working
  code of the screen's lane: THE RULE FOR INHERITED FILES holds; add
  `has_official_cua_frame_authority` beside it).
- The survey's other findings are in files that were already yours: the original's
  `serializeOutput` and `appendHookAdditionalContexts` go into
  `result_serialization.rs` (inner module `on_executor`); `createMcpToolDisplay` and the
  options form of `createToolResultDisplay` go into `result_display.rs` (`on_executor`). The
  type mismatches between the executor's deps and the tool context (the event emitter, the
  working-directory setter, the session store, the client mode) are bridged by private
  adapters in `call_runner.rs`, in the manner of the model adapter newtype of BRIEF-2; each
  one listed in your report as a place where one to one could not be kept.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `call_runner.rs` FIRST and WHOLE, in one pass while your context is fresh, wrapped in
   `#[cfg(any())] mod unverified { ... }`: read the original in parts of 300 lines and write
   as you read, guided by the survey. Three runs ended before a line of it was written; this
   run does not start anything else before the whole file stands.
2. The small callees: `tool/handlers/deferred_tool_call.rs` (then un-gate
   `resolve_deferred_tool_call`), `has_official_cua_frame_authority`, the `on_executor`
   additions of `result_serialization.rs` and `result_display.rs`; each with a test pinned by
   a probe.
3. Unwrap `call_runner.rs` in groups: the adapters, the helpers, `execute_tool_call_impl`,
   `execute_tool_call`.
4. Un-gate `execute`, `execute_batch`, `execute_schedule` and the
   `impl ToolExecutor for ToolExecutorImpl` block of `impl_.rs`; a test that runs one tool
   call end to end through `create_tool_executor(..)` as `Arc<dyn ToolExecutor>` over the
   shared test deps, pinned by a probe of the original (events, result, order). The moment it
   compiles: the line at the top of STATUS.md that lanes t5 and t6 wait for.
5. If the run still has room: R-T7-5, the background-task waiter (BRIEF-4, item 4).

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item.

## Report format

As BRIEF-4. Say first whether `call_runner.rs` is written whole, and whether
`impl ToolExecutor for ToolExecutorImpl` compiles.
