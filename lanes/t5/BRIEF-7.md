# Lane t5, seventh brief (2026-12-08): the tests first, then un-gating, then the skeletons

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section
whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole, `lanes/t5/BRIEF.md` (its rules bind you),
`lanes/t5/BRIEF-4.md` section "State you start from" (THE RULE FOR THE INHERITED FILES),
`lanes/t5/STATUS.md` (the top section, the file table, section 2 the promise rule, section 7
with the ninth run), the tops of `lanes/t8/STATUS.md`, `lanes/t11/STATUS.md`,
`lanes/t10/STATUS.md` and `lanes/t7/STATUS.md`, then this file. Bind the lane with
`./x claim t5`; builds use `ZC_LANE=t5`.

## State you start from

- Commit 1317fcf (the ninth run) and 1147d67: the requests of lanes t10 and t11 compile;
  `ThrownError` derives `Default` and has `context: Option<Box<Map<String, Value>>>`. Of the
  constructor's four direct callees, `initialize_message_history_from_context` and
  `start_mcp_startup` compile; `create_workflow_blocked_reminder` is gated on lane t8's
  `format_workflow_blocked_notification` (being written now) and lane t11's
  `enqueue_runtime_command`; `create_default_subagent_port` moved to the new lane t12 with
  `methods/subagent.rs` and `methods/subagent_messages.rs` (your list has 100 files).
- THE DEBT: three briefs in a row ordered the tests of the functions over the runtime, and
  three runs ended without them. The lane has 255 tests for about 6,000 lines of runtime
  methods; almost none of the functions over the runtime has one.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. THE TESTS, before anything else, while your context is fresh. For every function over the
   runtime that compiles in `methods/events.rs`, `message_persistence.rs`,
   `timeline_persistence.rs`, `background.rs`, `background_notifications.rs`, `residency.rs`,
   `context.rs`, `mcp.rs`, `config.rs` (`on_runtime`), `target.rs`,
   `workspace_checkpoint_persistence.rs`, `session_mode_port.rs`, `execution_state.rs`,
   `runtime_command_generation.rs`: a test written inside `#[cfg(any())]` beside the code with
   `WAITS ON: AgentRuntime::new`, its expected values pinned by a probe of the original run
   TODAY (one probe file per source file is fine; the probe builds the original's runtime over
   fakes, calls the function, prints the state it leaves). Write the Rust test against the
   construction helper the construction test will need: one `fn test_runtime(..)` in
   `agent_runtime.rs`, gated the same way, building the runtime over fake ports. Report the
   number of tests written per file.
2. Un-gating, as the blockers land (read the tops of the other lanes' STATUS.md first):
   `get_tools` after lane t8's `resolve_tool_search_mode`; then `persist_user_prompt`,
   `persist_synthetic_user_notice(_for_session)`,
   `persist_background_task_notification_batch`; `create_workflow_blocked_reminder` after
   lane t8's `format_workflow_blocked_notification`; the gated context functions.
3. The rest of the configuration functions over the runtime, `record_model_usage_fact`,
   `record_turn_usage_fact`.
4. `methods/index.rs`: the three `impl ... for AgentRuntime` blocks, written WHOLE and wrapped,
   every trait method one line that calls its free function at the path where it stands
   (yours, lane t10's, t11's, t12's, t6's: grep, do not guess); list every signature mismatch
   between a trait method and its free function in STATUS.md.
5. The lane's skeletons in bulk and wrapped, largest first: `compact` (468 lines of the
   original), `session_title` (419), `target_completion_verification` (405),
   `dynamic_workflow_run_settings` (397), `compact_persistence` (381),
   `title_generation_sidecar` (341), `dynamic_workflow_run_start` (325),
   `goal_summary_title` (296), `workspace_generate_text` (275), and the smaller ones.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item. Before
you call something missing, open the file and look.

## Rules

Those of `lanes/t5/BRIEF.md` and of BRIEF-4 (the full list stands in BRIEF-5, section
"Rules"), plus: every file you leave is formatted (`./x fmt-mine`: an unformatted file of the
last run failed the coordinator's scan); where code settles a race on threads the loser is
cancelled before the result becomes visible; a test never relies on thread start order.

## Report format

First the number of tests written and waiting on the constructor, per file. Then per file its
state, which gated functions were un-gated, every place where one to one could not be kept and
why, requests. Exact numbers.

## Addendum (2026-12-08, 06:20): lane t8's four blockers landed, and the executor is complete

All of item 2's waits on lane t8 are over (its commit follows 1147d67; exact signatures at the
top of `lanes/t8/STATUS.md`). Three of them differ from what your gated code assumes:
- `crate::tool::search::exposure::resolve_tool_search_mode(model: &dyn Model, mode:
  Option<ToolSearchMode>) -> Result<ResolvedToolSearchMode, ToolSearchModeError>`; `as_str()`
  on the result comes from the trait `ResolvedToolSearchModeName` (import it).
- `crate::runtime_task::workflow_notification_copy::format_workflow_blocked_notification(input)`
  takes `now: i64` (not `f64`), `ordinal` and `total` as `usize`.
- `crate::memory::directory::ensure_memory_directory_exists(&dyn FileSystemPort, &str,
  Option<&TraceContext>, Option<&dyn Logger>)` returns nothing (the original catches every
  error): the call in `context.rs` near line 331 drops its `?`.
Also landed: the tool executor is complete (`crate::tool::executor::create_tool_executor(..)`
is an `Arc<dyn ToolExecutor>` since commit f06c2ca), and
`result_display::on_executor::create_mcp_tool_display` exists. So do item 2 FIRST in this run
(it is short now and three other lanes wait on `get_tools`, `persist_user_prompt` and the
context functions), then item 1 (the tests), then the rest in the brief's order.
