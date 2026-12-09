# Lane t11 requests

## R-T11-9-1 (ninth run, 2026-12-09): a turn over the fixture rejects on store.readTarget
Seen: `runtime::methods::turn::runtime_tests::{a_plain_turn_answers_one_text,
a_turn_with_a_todo_write_call_runs_the_tool_and_answers}` reject with UNKNOWN_ERROR "Turn
execution failed", cause "store.readTarget is not a function". The original resolves both
(lanes/t11/turn_e2e_probe.ts rows `plain.*`, `tool.*`).
Root: `crates/zc-core/src/runtime/methods/stable_fork_boundary.rs` line 94
`let target = store.read_target(&session_id)?;` (lane t13). The original
(`stable-fork-boundary.ts` lines 67-70) reads
`typeof store.readTarget === "function" ? await store.readTarget(..) : null`, so a store
without readTarget (the original's recording test store has none) gives `null`. The fixture's
`RecordingSessionStore::read_target` (agent_runtime.rs `test_session_store`, lane t5) answers
`Err("store.readTarget is not a function")` to stand for the missing method, and the port
propagates it with `?`.
Fix options (one is enough): (a) lane t5: the fake answers `Ok(None)` for read_target, the
value every guarded original caller sees (stable-fork-boundary's typeof guard, resume.ts's
catch); (b) lane t13: give the trait a way to say "not supported" and map it to `None` there.
Both tests are gated `#[cfg(any())]` with this id; remove the gates when it lands.

## R-T11-3 DONE (lane t5 commit 1317fcf). R-T11-2: item 1 compiles; items 2-4 still gated (lane t5 STATUS).

## R-T11-4 (third run, 2026-12-08): callees that keep lane t11 functions gated

- Lane t5: `context::ensure_context_initialized` (gated, R-T5-12 with lane t3) keeps
  `control_only_turn::{emit_control_only_user_turn, run_control_only_turn_command,
  record_external_user_prompt}` gated, and through them the drain.
- Lane t5: `context_refresh::rebuild_context_prefix` (gated) keeps
  `turn_guide_drain::drain_inline_guide_for_next_request` and
  `turn_stop::finish_model_step_without_tool_calls` gated.
- Not written anywhere yet (skeletons): `methods::session_title`
  (`maybe_start_session_title_generation`, `maybe_start_deferred_session_title_generation`),
  `methods::goal_summary_title`, `methods::stable_fork_boundary`, `methods::compact`
  (`execute_manual_compact`, `auto_compact_if_needed`), `methods::plugin_reference`,
  `methods::rewind`, `repl::browser_turn_state` (`consume_browser_turn_state`),
  `helpers::agent_listing::append_runtime_agent_listing`, `read_session_todos_for_context`.
  `turn.rs`, `turn_loop.rs` and `browser_turn_screenshot.rs` wait on them.
- Lane t10: `turn_model_step::run_model_backed_turn_step` (wrapped) for `turn_loop.rs`.

## R-T11-1 VOID (coordinator, 2026-12-08): `TurnSteerInput` already has `tool_disallowlist` (last field); attachments are `PendingTurnAttachment` as in the original, converted field by field in `prompt_admission.rs`. Original text kept below.

`prompt-admission.ts` passes `toolDisallowlist` and `attachments` (the runtime's
`TurnAttachment[]`) into `steerTurn` / `enqueueDeferredInput`. The Rust
`zc_contracts::interfaces::session_port::TurnSteerInput` has no `tool_disallowlist` field, and
its `attachments` are `PendingTurnAttachment`s. `methods/prompt_admission.rs` (gated) cannot
pass them one to one. Asked: either a `tool_disallowlist: Option<Vec<String>>` on
`TurnSteerInput` (the original's internal steer input carries it), or a runtime-side steer input
type in `runtime/internal_methods.rs` (`SteerInputArg::Input`) that carries both.

## R-T11-3 (to the owner of `runtime/internal_methods.rs`): two trait methods drop the original's throw

`beginActiveTurn` and `reserveTurnStart` (steering.ts lines 328, 358) throw
`createTurnInProgressError(...)` when a turn is active or reserved. The trait declares
`fn begin_active_turn(...) -> ActiveTurnSteeringState` and `fn reserve_turn_start(...)` (no
result). Asked: `-> Result<ActiveTurnSteeringState, RuntimeError>` and
`-> Result<(), RuntimeError>`. `methods/steering.rs` is written with the `Result` forms.

## R-T11-2 (to lane t5): callees of the command queue that do not compile yet

The drain of `methods/runtime_command_queue.rs` (and through it `enqueue_runtime_command`, on
the path to the runtime's constructor) waits on these lane t5 functions:
- `methods::dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started` (file
  wrapped in `mod unverified`).
- `methods::background_notifications::persist_background_task_notification_batch` and
  `persist_background_task_notification_command` (gated).
- `methods::subagent_messages::persist_subagent_message_command(runtime, &SubagentMessageRuntimeCommand, mid_turn: bool) -> Result<MessageId, RuntimeError>` (not written).
- `methods::target::execute_target_continuation_command(runtime, TargetContinuationRuntimeCommandOptions) -> Result<Option<TurnResult>, RuntimeError>` (not written).
