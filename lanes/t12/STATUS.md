# Lane t12 status: the subagent runner

## THIRD RUN (2026-12-09): END

- Tests written: 3, all run, all pass (expected values from probes run today):
  `subagent_messages::tests::a_persisted_subagent_message_is_a_tagged_user_entry_and_no_event_without_a_store`
  (lanes/t12/messages_probe.ts), `subagent::runner::on_runtime::tests::the_agent_type_resolution_of_a_run_is_the_originals`
  (lanes/t12/runner_probe.ts), `..::a_foreground_run_writes_the_originals_files_and_events`
  (lanes/t12/port_files_probe.ts; writes under lanes/t12/scratch/port_out_rs).
- NOT written: the end-to-end child run through `create_default_subagent_port` with a scripted
  model. Root outside the lane: a plain text turn over the fixture fails today (lanes/t11/REQUESTS.md
  R-T11-9-1, "store.readTarget is not a function"; lane t11 gated its own plain-turn tests on it),
  and `TestRuntimeModel` has no working stream (a scripted model lives only in turn.rs's tests).
- Inner module `waiting` renamed `explore_port`; its only user outside runner.rs (methods/subagent.rs) updated.
- Last `ZC_LANE=t12 ./x test -p zc-core --lib -- subagent:: runtime::`: 302 passed, 0 failed, 458 filtered out.

## THIRD RUN (2026-12-09): GATES LIFTED (interim, items 1 to 3)

- `methods/subagent.rs::run_explore_agent_child`: the gated child block is LIVE (child built
  with `AgentRuntime::new`, run with `execute_turn`, original order). The transitional error
  text is gone (`grep -c 'cannot be constructed yet'` = 0); `#[allow(dead_code)]` x2 and the
  gated `lock` removed; the gated `use { .. }` is live.
- Name fixes at un-gating: telemetry deps = None (not ported); config `mode` converted from the
  execution state's mode by serde (same wire string); `create_response_id: None`;
  `close_session(BrowserControlListInput, cancel)` with `Unsupported` = absent optional method;
  `session_entries` `Unsupported` = no entries, other errors propagate; the coordinator enqueue
  converts the port's input to the runtime's (typed child session id) and answers `Ok(())`;
  `ensureSessionPersistedForExternalActivity` = `events::ensure_session_persisted` (the
  one-line delegation methods/config.rs documents; trace given). Two private adapters:
  `ChildEventSink` (the sink contract returns no value: the closure's error is dropped) and
  `SteerableChildRuntime` (`steering::steer_turn`; an `Err` becomes a `turn_not_steerable`
  rejection because `SteerableRuntime::steer_turn` returns no Result).
- `subagent_messages.rs::enqueue_subagent_message`: gate lifted, calls `enqueue_runtime_command`.
- Notification closure: gate lifted (lane t5 un-gated `enqueue_background_task_notification`).
- ONE statement gate left: `resume_from_store(&child_runtime, Some(resume_options))?;` in the
  resume branch, WAITS ON `crate::runtime::methods::resume::resume_from_store` (lane t5: the
  file holds no `resumeFromStore`). While absent a resumed child does not import its history.
- Not kept 1:1: `toolScheduler: deps.toolScheduler ?? defaultScheduler`: the fallback is not
  passed (`default_tool_scheduler()` is `&'static`, deps need an `Arc`).

## SECOND RUN (2026-12-08): COMPILE NOW

- `crate::runtime::methods::subagent_messages::on_runtime::persist_subagent_message_command(runtime: &AgentRuntime, command: &SubagentMessageRuntimeCommand, mid_turn: bool) -> Result<MessageId, RuntimeError>`
  (lane t11: un-gate your call; 0 diagnostics in the file).
- `crate::runtime::methods::subagent_messages::on_runtime::enqueue_subagent_message(runtime: &AgentRuntime, input: EnqueueSubagentMessageInput)`
  compiles with ONE STATEMENT GATE (R-T10-12): `enqueue_runtime_command(runtime, RuntimeCommand::SubagentMessage(Box::new(command)));`
  WAITS ON `crate::runtime::methods::runtime_command_queue::enqueue_runtime_command` (lane t11);
  while absent the command is built and logged, then dropped. Un-gating: drop the `cfg` on the
  statement and its `use`, and the `#[cfg(not(any()))] drop(..)` line.
- `crate::subagent::runner::on_runtime::waiting::create_explore_subagent_port(options: ExploreSubagentPortOptions) -> ExploreSubagentPort`
  with `impl SubagentPort for ExploreSubagentPort`: COMPILES. The whole of `runner.ts` in
  `runner.rs` compiles; no gate left in the file (the module keeps the name `waiting`).
  Fixes at un-gating: `contract::True`, `super::super::task_status_text`, `max_turns` u64->i64,
  `timeoutMs` as `Option<Number>`, `ThrownError.context` boxed, clones scoped so the
  background return reads the outer `request`/`lifecycle`; the timer's unread outer `promise`
  dropped (the race mailbox is fed by `notify`); `CompletedAgentRun.events` kept, unread.
- `crate::runtime::methods::subagent::on_runtime::create_default_subagent_port(runtime: &AgentRuntime, deps: &AgentRuntimeDeps) -> Option<Arc<dyn SubagentPort>>`:
  COMPILES (lane t5: un-gate your call). The whole of `on_runtime` compiles except TWO gates:
  1. In `run_explore_agent_child`: ONE gated block statement `#[cfg(any())] { let (agent_telemetry, ..) = ..; .. let child_runtime = AgentRuntime::new(..); .. return Ok(ExploreSubagentRuntimeResult { .. }); }`,
     WAITS ON `crate::runtime::agent_runtime::AgentRuntime::new` (and, inside, lane t11's
     `methods::turn::execute_turn`). While absent: every validation, model, tool, MCP and skill
     resolution before it runs, then the run fails with `Err("The child runtime cannot be
     constructed yet (AgentRuntime::new is gated)")`. Un-gating: drop the
     `#[cfg(not(any()))] { .. }` fallback and the `cfg` on the block and on the gated `use { .. }`.
  2. In the port's `enqueue_parent_task_notification` closure: `enqueue_background_task_notification(&runtime, notification);`
     WAITS ON `methods::background_notifications::enqueue_background_task_notification` (lane
     t5 -> lane t11's `enqueue_runtime_command`); while absent the notification is dropped.
- Additions in methods/subagent.rs: private `SubagentPortDeps` (owns the 9 fields of
  `AgentRuntimeDeps` the port reads: deps is consumed by the constructor and not `Clone`);
  runner `clock` = `SystemClock`; off-peak removed in 4 places (R-T5-21); origin meta converted
  between the contracts and the shared-protocol type by serde (same wire shape).
- Tests: no new test written this run. Last `ZC_LANE=t12 ./x test -p zc-core --lib --
  subagent:: runtime::`: 289 passed, 0 failed, 451 filtered out. Clippy lints fixed (10).
- NEXT: when `AgentRuntime::new` compiles, lift gate 1 and fix its names; write the
  `#[cfg(any())]` runtime tests (WAITS ON: AgentRuntime::new) pinned by `lanes/t12/runner_probe.ts`.


## Free functions that compile

- `crate::subagent::runner::on_runtime::aggregate_model_usage(events: &[SessionEvent]) -> Option<ModelUsage>`
- `crate::subagent::runner::on_runtime::resolve_subagent_tool_use_count(events: &[SessionEvent]) -> i64`
- `crate::subagent::runner::on_runtime::{add_usage(&mut ModelUsage, &ModelUsage), add_optional_usage_number(&mut Option<i64>, Option<i64>), resolve_total_tokens(&ModelUsage) -> Option<i64>, is_record(&Value) -> bool}`
  (pub because their callers wait gated; test pinned by lanes/t12/runner_probe.ts)

NOT compiling (the two the constructor waits on):
- `crate::subagent::runner::on_runtime::waiting::create_explore_subagent_port(options: ExploreSubagentPortOptions) -> ExploreSubagentPort`
  (impl `SubagentPort`): WAITS ON lane t8's `subagent::completion_notification` (R-T12-1).
- `crate::runtime::methods::subagent::on_runtime::create_default_subagent_port(runtime: &AgentRuntime, deps: &AgentRuntimeDeps) -> Option<Arc<dyn SubagentPort>>`:
  WAITS ON the above, `AgentRuntime::new` and the free functions of R-T12-3, lane t8's
  skeletons of R-T12-2.

## Files

- `crates/zc-core/src/subagent/runner.rs`: screen code and its tests unchanged. `on_runtime`
  holds the WHOLE of `runner.ts` (every function, original order). Group 1 unwrapped (usage of a
  child: 6 functions + 1 test, 0 diagnostics, clippy clean, fmt). Everything else gated in
  place in `on_runtime::waiting` (`#[cfg(any())]`, written, not compiled; its `use` paths
  already point one level up: `super::super::` for the screen's functions, `use super::*` for
  group 1). Next group: types (lifecycle, abort handle, timers), then the lifecycle, profile
  resolution and file writers (pure enough to compile now; dead-code unless pub), then the
  port once R-T12-1 lands.
- `crates/zc-core/src/runtime/methods/subagent.rs`: screen code unchanged. `on_runtime` holds the
  WHOLE of `methods/subagent.ts` (createDefaultSubagentPort with runExploreAgent and the child
  runtime, the model factories, the tool allowlist over the registry, the MCP access and its
  checks, the FilteredSkillPort with the computer-use policy, the validation), wrapped
  `#[cfg(any())]`: written, not compiled. Many Rust field and type names inside are by the name
  rules and unchecked (config/deps fields were checked against types.rs; off-peak, browser,
  telemetry, sink and option types are not).
- `crates/zc-core/src/runtime/methods/subagent_messages.rs`: untouched (lane t5's gated
  `on_runtime`; still WAITS ON enqueue_runtime_command, ensure_context_initialized,
  persist_synthetic_user_notice_for_session).

## Where one to one could not be kept

runner.rs:
- `normalize("NFKC")`: no Unicode normalization tables in the crate (no new dependency); only
  the fullwidth ASCII forms (U+FF01..U+FF5E) and U+3000 are mapped. `\p{White_Space}` is
  `char::is_whitespace` (same set); `\p{Pd}` is listed.
- `Promise.race` in `run`: one mailbox; the background-request waiter runs on a child token
  that is cancelled right after the race, before the winner is used (JS leaves it pending).
- `options.clock` added (Date.now, setTimeout).
- An `AbortController`'s reason is stored beside its token (`SubagentTaskAbortHandle`), first
  reason wins, stored before the cancel.
- Errors cross the port as `PortError` (a core error is named `CoreError`; its context does not
  cross, as for every port of the crate).
- `selectExecutionErrorMessage` takes a JSON value: the thrown `RuntimeError` is rendered as
  `{name, message, code, context, retryable, cause}` first.
- Node's I/O error texts are Rust's `io::Error` texts.
- Group 1 stands after `mod waiting` (the gate boundary), not between `writeAgentMetadataFile`
  and `resolveAllowedTools`.
- `profileSnapshot` in metadata.json is the serde form of `AgentProfile` (key order of the
  struct, not of the original's object).

methods/subagent.rs:
- `this` in the port's closures is `runtime.weak()` (the runtime owns the port).
- off-peak is called as written (PORTING section 7 keeps its types; the functions are lane t5's).
