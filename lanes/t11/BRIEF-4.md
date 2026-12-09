# Lane t11, fourth brief (2026-12-08): un-gate what landed, then turn.rs in groups

Read first: `lanes/t11/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15), the top section of `lanes/t11/STATUS.md` (the per-file state your
predecessor left), the top two sections of `lanes/t5/STATUS.md` (what compiles there since
your gates were written), then this file. Bind the lane with `./x claim t11` before the first
edit; builds use `ZC_LANE=t11`.

## State you start from

- Commit bae20b3. Of your 20 files: 6 done, 5 done except gated items, 9 written and not
  compiled, 0 not written. 78 `#[cfg(any())]` gates stand in the lane.
- Landed in other lanes since those gates were written (all compile; exact signatures at the
  top of `lanes/t5/STATUS.md`): `methods::context::ensure_context_initialized`,
  `methods::context::get_skill_catalog`, `methods::context_refresh::rebuild_context_prefix`,
  `methods::background_notifications::persist_background_task_notification_batch` and
  `_command`, `methods::resume::read_session_todos_for_context`,
  `methods::config::on_runtime::get_tools`, `methods::message_persistence::{persist_user_prompt,
  persist_synthetic_user_notice, persist_synthetic_user_notice_for_session}`,
  `helpers::agent_listing::append_runtime_agent_listing`. Your own `steering::steer_turn`
  compiles.
- Lane t5 runs BESIDE you now and writes, first of all, the six skeletons your files call:
  `methods/compact`, `session_title`, `rewind` (`execute_rewind_command`),
  `goal_summary_title`, `stable_fork_boundary`, `plugin_reference`; then
  `target::execute_target_continuation_command` and
  `dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started`. Lane t10 runs
  beside you too and un-wraps `turn_model_step::run_model_backed_turn_step`. Re-read the top
  of their STATUS.md files before every group: a gate written an hour ago may be void.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. Two imports lane t5 found wrong: `turn_loop.rs` takes `read_session_todos_for_context`
   from `methods::resume` (not `methods::todos`); `turn.rs` takes `execute_rewind_command`
   from `methods::rewind` (lane t5's file, being written now).
2. Un-gate everything whose wait is over, file by file, callee first:
   `turn_guide_drain` (waited on `rebuild_context_prefix`), then
   `turn_stop::finish_model_step_without_tool_calls` with its three helpers;
   `control_only_turn::{emit_control_only_user_turn, run_control_only_turn_command,
   record_external_user_prompt}`; the three gated functions of `goal_state_reminder`;
   `runtime_reminder_persistence`, `microcompact`, `browser_turn_screenshot` out of their
   wrappers; `prompt_admission`, `runtime_command_submit`, `runtime_command_active_loop`,
   `target_continuation_loop` out of `mod waiting` as far as their callees compile.
3. `turn.rs` (1,986 lines, the largest wrapped file of the lane) in GROUPS, callee first, up
   to `execute_turn_command`. A callee in a lane t5 skeleton is gated in place with
   `WAITS ON: <path>`, never a reason to leave the group wrapped.
4. `turn_loop.rs` out of its wrapper up to the call of lane t10's
   `run_model_backed_turn_step` (that one function gated in place until it compiles).
5. `runtime_command_queue::enqueue_runtime_command` and the drain as far as their callees
   allow. The moment `enqueue_runtime_command` compiles, its path and signature go to the TOP
   of `lanes/t11/STATUS.md`: lane t5's `enqueue_background_task_notification` and
   `create_workflow_blocked_reminder` and lane t12's `enqueue_subagent_message` wait on it.
6. Tests as before: a pure function live, a function over the runtime inside `#[cfg(any())]`
   with `WAITS ON: AgentRuntime::new`, every expected value pinned by a probe run today.

## The knot at the end (know it, do not cut it)

`AgentRuntime::new` calls the tooling whose closures call `steer_turn` and the command queue,
and the subagent port builds a child runtime with `AgentRuntime::new`. All of it compiles
together or not at all. Keep the call of a still gated function inside the smallest function
that can carry it and gate only that one. No stand-in, no placeholder body.

## Rules

Those of `lanes/t11/BRIEF.md`, unchanged. Only your files and `lanes/t11/`. A callee of
another lane that does not compile is never a reason to stop. Before you call something
missing, open the file and look (grep, do not guess a path twice). Unwrap in groups; every
edit sequence is brace-balanced and re-read before a build; a build failure in a file of
another lane is retried twice (another agent is mid-edit) before it is reported. Where code
settles a race on threads the loser is cancelled before the result becomes visible; a test
never relies on thread start order. The crate compiles when you stop; every file you leave is
formatted (`./x fmt-mine`).

## Report format

First: how many of the 20 files are done, done except gated items, written and not compiled;
the count of `#[cfg(any())]` gates left in the lane (78 at the start); whether
`run_control_only_turn_command`, `execute_turn_command`, `run_turn_loop` and
`enqueue_runtime_command` compile. Then every place where one to one could not be kept and
why, requests, and the counts of your last `ZC_LANE=t11 ./x test -p zc-core --lib runtime::`.
