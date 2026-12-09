# Lane t7, fifth brief (2026-12-07): three small files, the call runner, the trait impl

Read first, in this order: `lanes/t7/BRIEF-4.md` whole (its reading order, the rule for the
inherited files and its rules bind you unchanged), `lanes/t7/STATUS.md` (the top, the file
table, the next steps), `lanes/t7/REQUESTS.md`, then this file. Bind the lane with
`./x claim t7` before the first edit; builds use `ZC_LANE=t7`.

## State you start from

- Commit 0ac56e9: `permission_flow.rs` and `batch_runner.rs` are done; `authorize_app_tool`
  compiles; 223 tests of `tool::` passed. Still gated in `impl_.rs`: `execute` (waits on
  `call_runner.rs`), `execute_batch` and `execute_schedule` (wait on `execute`), and the
  `impl ToolExecutor for ToolExecutorImpl` block. `call_runner.rs` is a one-line skeleton.
- The coordinator's answer to R-T7-10 is ownership again. Five more files are yours (60 in
  your list), all one-line skeletons with no screen code in them: `tool/deferred_call.rs`
  (58 TypeScript lines), `tool/model_contract.rs` (33), `tool/index.rs` (9, the barrel),
  `embedded_search/capability.rs` (54) and `embedded_search/shell.rs` (15). Lane t5's
  `resolve_runtime_embedded_search_enabled` waits on `resolve_embedded_search_branch_
  capability` of the capability file too.
- The runtime tooling (lane t6) and the runtime's constructor (lane t5) wait on one line of
  your STATUS.md: that `create_tool_executor(..)` coerces to `Arc<dyn ToolExecutor>`.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The three callees, each whole, with tests pinned by a probe: `embedded_search/shell.rs`
   and `embedded_search/capability.rs`, `tool/model_contract.rs`, `tool/deferred_call.rs`;
   then the barrel `tool/index.rs` as far as its entries compile. Their paths and signatures
   at the top of STATUS.md the moment they compile (lane t5 reads the capability line).
2. `call_runner.rs` WHOLE in one pass, wrapped, read from the original in parts (821 lines):
   do not stop after the part you can compile. Then unwrap it in groups: the model adapter
   newtype of the ruling in BRIEF-2, the helpers, `execute_tool_call_impl`,
   `execute_tool_call`. What `result_display.rs` lacks for it (`create_mcp_tool_display`)
   goes into that file's inner module `on_executor`.
3. Un-gate `execute`, `execute_batch`, `execute_schedule` and the
   `impl ToolExecutor for ToolExecutorImpl` block of `impl_.rs`. A test that runs one tool
   call end to end through `create_tool_executor(..)` as `Arc<dyn ToolExecutor>` over the
   shared test deps, pinned by a probe of the original (events, result, order).
4. If the run still has room: R-T7-5, the background-task waiter (BRIEF-4, item 4).

A callee of another lane that does not compile is never a reason to stop: gate the calling
function in place with `WAITS ON:`, write the request, and take the next item.

## Report format

As BRIEF-4. Say first whether `impl ToolExecutor for ToolExecutorImpl` compiles.
