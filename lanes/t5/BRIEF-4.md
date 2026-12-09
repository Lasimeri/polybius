# Lane t5, fourth brief (2026-12-07): the walls come down (19 more files), then the methods

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole: bulk, wrapping, unwrap in GROUPS), `lanes/RUNTIME-CYCLE-2026-12-07.md`
whole (its last section is the ruling: a runtime method is called as the callee file's free
function with the runtime as first argument), `lanes/t5/BRIEF.md` (what one to one means; its
rules bind you), `lanes/t5/STATUS.md` (the top section, the file table, the promise rule,
section 7 with the sixth run and its next steps; read the rest only where you need it), then
this file. Bind the lane with `./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

- Commit e9faec6: `methods/events.rs`, `message_persistence.rs` and `timeline_persistence.rs`
  call free functions; `create_event`, `notify_event_sinks`, `is_session_persisted`,
  `persist_message`, `persist_part`, `rebuild_projection`, `record_pending_model_change`
  compile; the rest of the three files is gated in place. Still wrapped: `context.rs`,
  `context_refresh.rs`, `residency.rs`, `model_streaming_event.rs`,
  `dynamic_workflow_blocked_reminder.rs`. Part 2 of BRIEF-3 (the model files) is not written.
- Your predecessor stopped because callees lived in files of idle lanes. The coordinator's
  answer to R-T5-11 and R-T5-16 is ownership: the 19 runtime files that lanes t2, t3 and t4
  held are YOURS now (`guard-manifest/lanes/t5.files`, 151 files):
  - from t4: `methods/config.rs`;
  - from t2: `methods/workspace_checkpoint_persistence.rs`, `methods/workspace_fork.rs`,
    `methods/compact_active.rs`, `methods/compact_active_helpers.rs`,
    `methods/compact_summary_model_request.rs`, `helpers/compact.rs`,
    `helpers/compact_preservation.rs`, `helpers/compact_post_reminders.rs`,
    `helpers/compact_selection.rs`, `helpers/rewind.rs`;
  - from t3: `methods/subagent.rs`, `methods/subagent_messages.rs`,
    `methods/turn_output_token_continuation.rs`, `helpers/subagent_interaction_broker.rs`,
    `helpers/subagent_selection.rs`, `helpers/plan_file_continuity.rs`,
    `helpers/agent_listing.rs`, `helpers/runtime_reminders.rs`.
- THE RULE FOR THESE 19 FILES: they hold working code with tests, written over narrow host
  traits, and the installed program's screen (`crates/polybius/src/chat*.rs`, lanes t2 and t3)
  calls it every day. That code, its public signatures and its tests stay exactly as they are
  and keep passing. You ADD the port of the original's function over `runtime: &AgentRuntime`
  beside it. Where the logic is the same, the new function reaches the existing core (for
  instance by implementing the file's host trait for `AgentRuntime` in that file, or by a
  thin function that reads the fields under the lock and calls the pure core): never a second
  copy of the logic. After every one of these files: `./x mine -p polybius` shows 0 errors and
  the file's own tests pass.
- Running beside you: lane t6 (`runtime/helpers/`: the scheduler alias, then
  `initialize_runtime_tooling`) and lane t7 (`create_tool_executor`). Read the top of their
  STATUS.md files before you decide that something of theirs is missing.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. What `append_event` waits on: `record_tool_usage_from_event` of
   `methods/usage_observability.rs` (yours; port what it needs, the whole file if it is
   small), and the two writers of `methods/workspace_checkpoint_persistence.rs` over
   `&AgentRuntime` (R-T5-11). Then un-gate `append_event`, its aggregate log, the durable
   persist, the two process-wide maps and `session_event_state_delete` in `events.rs`, then
   unwrap `model_streaming_event.rs`. `append_event` is the most called function of the
   runtime: lanes t6 and t7 wait on it.
2. `methods/config.rs` (R-T5-16): `get_session_model_selection`, `set_session_model_selection`
   (config.ts lines 96 to 110, missing so far), `get_plan_enabled`, `get_tools` and every other
   getter of config.ts that the trait `AgentRuntimeCoreMethods` declares, as free functions
   over `&AgentRuntime`. Then un-gate `persist_session`, `persist_user_prompt`,
   `persist_synthetic_user_notice(_for_session)`, `persist_assistant_message` and the two
   gated functions of `timeline_persistence.rs`.
3. The tests your predecessor owed: for every function of parts 1 and 2 of BRIEF-3 and of this
   brief that needs a constructed runtime, the test written now inside `#[cfg(any())]` beside
   the code with `WAITS ON: AgentRuntime::new`, its expected values pinned by a probe of the
   original today (not later).
4. The wrapped files: `context.rs`, `context_refresh.rs`, `residency.rs` (port
   `has_active_or_queued_turn_work` where the original has it), then
   `dynamic_workflow_blocked_reminder.rs` (port `enqueue_background_task_notification` where
   the original has it; name the lane t3 skeleton it needs if that one is still missing).
5. Part 2 of BRIEF-3 in bulk and wrapped, then unwrapped in groups: the rest of
   `runtime_model`, `model`, `model_status`, `model_token_limits`, `model_runtime_headers`,
   `turn_model`, `turn_model_step`, `turn_model_step_usage`, `turn_step_finish`.
6. When `create_tool_executor` (top of `lanes/t7/STATUS.md`), `initialize_runtime_tooling` and
   the alias `ProjectMemoryExtractionScheduler` (top of `lanes/t6/STATUS.md`) compile: un-gate
   the field `memory_extraction_scheduler`, `AgentRuntime::new`, `impl Drop`,
   `close_browser_session`; the construction test (pinned by a probe); then un-gate the tests
   of item 3. If one of the three is missing when you get here, say which and go on with the
   next method files of your plan.

Keep the top of `lanes/t5/STATUS.md` current after every file: the exact list of free functions
that compile (path and signature, one line each).

## Rules

Those of `lanes/t5/BRIEF.md`, unchanged: only your files and `lanes/t5/`; no new file, no new
dependency, no manifest change; no `todo!()` or placeholder in a done file; every expected
value pinned by the original (`./x js <probe>`); scratch only, no machine path in a test,
nothing under the user's home; no agent id, session id or request id in any file; no
non-ASCII character in a Rust file; every build through `./x`; never dump a large file or a
long build log into your context; a wrapped file is formatted (`./x fmt-mine`); every edit
sequence is brace-balanced before a build; no commit, no push, no rack, no tunnel, no outside
network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings.
The crate compiles when you stop.

## Report format

Per file: done with its test count, compiles with its test waiting on the constructor, done
except gated items (each with its `WAITS ON`), written and still wrapped, or not written.
Whether `append_event` compiles. Whether the runtime constructs. Every place where one to one
could not be kept and why, requests. Exact numbers.
