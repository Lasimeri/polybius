# Lane t6, fifth brief (2026-12-08): what the compaction path and the turn wait on

This brief replaces the ORDER of `lanes/t6/BRIEF-4.md`; that file's items and rules stand.

Read first: `lanes/t6/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15; the last section, ruling R-T5-21), the top section of
`lanes/t6/STATUS.md`, `lanes/t6/BRIEF-4.md`, the top section of `lanes/t5/STATUS.md` (what
compiles in the runtime lane today), then this file. Bind the lane with `./x claim t6` before
the first edit; builds use `ZC_LANE=t6`.

## State you start from

- Head d20cacb. Since your fourth brief was written: lane t11's `steering::steer_turn`
  compiles; lane t5's `ensure_context_initialized`, `rebuild_context_prefix`, `get_tools`,
  `to_schedule_state`, `record_model_usage_fact`, `compact_persistence` compile; lane t7's
  tool executor is complete (`impl ToolExecutor for ToolExecutorImpl`).
- WRITTEN AND GATED ON YOUR FILES today: lane t5's
  `compact_active::on_runtime::compact_active_conversation` (the whole compaction path of the
  turn loop and the model step hangs on it) waits on `prepare_runtime_provider_request` and
  `reset_project_memory_recall`; lane t11's `turn.rs` (1,986 lines, wrapped) waits on your
  project memory functions; lane t5's `mcp::initialize_mcp` waits on `register_mcp_tools`;
  lane t5's `plugin_reference::inject_plugin_reference_reminder_from_turn` waits on the
  module `crate::plugin_reference`.
- SEVEN FILES JOINED THE LANE with this brief (`guard-manifest/lanes/t6.files`, 55 files):
  `mcp/index.rs` (1,058 Rust lines), `mcp/name.rs` (111), `mcp/app_tools.rs` (4 lines;
  original 157), and the four one-line skeletons `plugin_reference/{catalog, index,
  references, reminder}.rs` (original 82, 25, 96, 294 lines).
  THE RULE FOR `mcp/index.rs` AND `mcp/name.rs`: they hold WORKING CODE the installed
  program's screen calls, with tests. That code, its public signatures and its tests stay
  exactly as they are and keep passing; you ADD the original's functions beside them (an
  inner module `on_runtime` where a name would clash), reaching the existing core where the
  logic is the same, never a second copy. After every change `./x mine -p polybius` shows 0
  errors.
- Lanes t10 (the model step) and t8 (blockers) run beside you now; lanes t5, t13 and t11
  follow and read the top of your STATUS.md.

## Work, in this order. Stop and report at a finished item when your context has grown large.

1. `prepare_runtime_provider_request` out of its gate against the real `build_tool_exposure`
   (item 2 of the fourth brief), its test pinned by a probe. Path and signature at the TOP of
   `lanes/t6/STATUS.md` the moment it compiles.
2. `project_memory_recall::reset_project_memory_recall` and every other project memory
   function that `turn.rs` or `compact_active.rs` names (grep both files for
   `project_memory`), out of their gates (item 4 of the fourth brief, these first).
3. R-T5-13: `mcp/index.ts` line 76, `registerMcpTools(registry, mcpPort, descriptors,
   options)` with the options the original has (`allowedTools`, `disallowedTools`,
   `officialCuaServerNames`, `pluginIdByServerName`, ...), as
   `crate::mcp::index::register_mcp_tools`. The screen's `mcp_tool_entries` is the same logic
   without the registry and the options: one core, two entry points. Then
   `mcp/app-tools.ts` (157 lines) whole. Path and signatures at the top of STATUS.md: lane
   t5 un-gates `initialize_mcp` and four more functions on them.
4. The module `crate::plugin_reference`, whole, one to one: `reminder.ts` (294 lines) first,
   then `references.ts` (96), `catalog.ts` (82), `index.ts` (25, the barrel). Tests pinned by
   a probe. Path and signatures at the top of STATUS.md.
5. `turn_errors::error_record` carries `context` (item 1 of the fourth brief).
6. `initialize_runtime_tooling` (item 3 of the fourth brief): `steer_turn` compiles now; what
   still waits (expected: lane t11's `enqueue_runtime_command`) is gated in place in the
   smallest function that can carry the call.
7. The rest of items 4 and 5 of the fourth brief; R-T10-9 of `lanes/t10/REQUESTS.md`
   (`is_meta_user_context_message` and `find_latest_user_message_from_end` accept the agent's
   message type, so that a copy per message in lane t10's `context_usage.rs` can go).

## Rules

Those of `lanes/t6/BRIEF.md` and of the fourth brief, unchanged. Only your files and
`lanes/t6/`. A callee of another lane that does not compile is never a reason to stop: gate
the calling function in place with `WAITS ON: <path>`, write the request, take the next item.
Before you call something missing, open the file and look. `zc-regex` IS a dependency of
zc-core: a pattern of the original is a `zc_regex` pattern. No test opens a real MCP server
or a real configuration: scripted fakes and scratch directories only; every path a probe
writes lies under `lanes/t6/scratch`. Every edit sequence is brace-balanced and re-read before
a build; keep every file compiling between edit groups; a build failure in a file of another
lane is retried twice before it is reported. The crate compiles when you stop; every file you
leave is formatted (`./x fmt-mine`).

## Report format

Per item 1 to 7: what compiles (path and signature), what is gated and on what, what is not
done. Every place where one to one could not be kept and why, requests, and the counts of
your last `ZC_LANE=t6 ./x test -p zc-core --lib -- runtime:: mcp:: plugin_reference::` run
(one filter before `--`, the module filters after it).
