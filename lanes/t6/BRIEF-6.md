# Lane t6, sixth brief (2026-12-08): the plugin reference module, then the runtime tooling

Read first: `lanes/t6/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; rulings R-T5-15, R-T5-21 and R-T10-12 in its last sections), the top section of
`lanes/t6/STATUS.md` (your predecessor's run), `lanes/t6/BRIEF-5.md` (its items 4 to 7 are
this brief), then this file. Bind the lane with `./x claim t6` before the first edit; builds
use `ZC_LANE=t6`.

## State you start from

Commit c8ac416 = your predecessor's run: `prepare_runtime_provider_request`, the project
memory recall, extraction and agent, `mcp::index::register_mcp_tools` and `mcp::app_tools`
compile. Not started: the module `crate::plugin_reference` (four one-line skeletons, 497
lines of the original), `error_record`'s context, `initialize_runtime_tooling`, the dream
corrections, the tests. Lanes t11 (the turn loop, `turn.rs`, the command queue), t5 (the
compaction path) and t13 (the rewind family) run beside you.

## Work, in this order. Stop and report at a finished item when your context has grown large.

1. The module `crate::plugin_reference`, whole, one to one: `reminder.ts` (294 lines) first,
   then `references.ts` (96), `catalog.ts` (82), `index.ts` (25, the barrel). Tests pinned by
   a probe. Paths and signatures at the TOP of `lanes/t6/STATUS.md` the moment they compile:
   lane t5's `methods::plugin_reference::inject_plugin_reference_reminder_from_turn` is
   written and gated on it, and `turn.rs` calls that.
2. `initialize_runtime_tooling` (`runtime/helpers/runtime_tools.rs`): a direct callee of the
   runtime's constructor. Correct every import and call against the real signatures (grep the
   files; `steer_turn` compiles, the tool executor is complete, `register_mcp_tools`
   compiles); what still waits (expected: lane t11's `enqueue_runtime_command`) is gated as
   ONE STATEMENT under ruling R-T10-12, so that the function itself compiles. The top of
   STATUS.md lists every gate left between this function and the original.
3. `project_memory_dream`: the four corrections of R-T8-11 (`lanes/t8/REQUESTS.md`:
   `read_dream_last_consolidated_at` returns `i64`; `AcquireDreamLockInput` takes
   `now_ms: Option<i64>` and `pid: Option<i64>`; the dream call writes `abort_signal: None`;
   `collect_dream_touched_paths` takes a `&ModelToolCall`), then the file out of its gates.
4. `turn_errors::error_record` carries `context` when the error has one (item 1 of the
   fourth brief), pinned by a probe.
5. R-T10-9: `is_meta_user_context_message` and `find_latest_user_message_from_end` accept
   the agent's message type; then the tests for `gen_ui_output` and
   `permission_grant_resume` (inside `#[cfg(any())]` with `WAITS ON: AgentRuntime::new`).

## Rules

Those of `lanes/t6/BRIEF.md` and of the fifth brief, unchanged. Only your files and
`lanes/t6/`. A callee of another lane that does not compile is never a reason to stop.
Before you call something missing, open the file and look. `zc-regex` IS a dependency of
zc-core: a pattern of the original is a `zc_regex` pattern. No test opens a real MCP server,
a real plugin directory or a real configuration: scripted fakes and scratch directories only;
every path a probe writes lies under `lanes/t6/scratch`. Every edit sequence is brace-balanced
and re-read before a build; keep every file compiling between edit groups; a build failure in
a file of another lane is retried twice before it is reported. The crate compiles when you
stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

Per item 1 to 5: what compiles (path and signature), what is gated and on what, what is not
done. Whether `initialize_runtime_tooling` compiles and the list of statement gates in it.
Deviations from one to one and why, requests, and the counts of your last
`ZC_LANE=t6 ./x test -p zc-core --lib -- runtime:: mcp:: plugin_reference::` run.
