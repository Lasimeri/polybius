# Lane t11, fifth brief (2026-12-08): the turn loop, then turn.rs to execute_turn_command

Read first: `lanes/t11/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15; the last three sections: rulings R-T5-21 and R-T10-12, and the
dissolution of lane t10 into this lane), the top section of `lanes/t11/STATUS.md` and the
header of `runtime/methods/turn.rs` (your predecessor's list of every waiting call and of
the errors to fix at unwrap), the top sections of `lanes/t10/STATUS.md`, `lanes/t5/STATUS.md`,
`lanes/t8/STATUS.md` and `lanes/t6/STATUS.md` (what compiles there today), then this file.
Bind the lane with `./x claim t11` before the first edit; builds use `ZC_LANE=t11`.

## State you start from

- Commit 2ac3b04. THE MODEL STEP COMPILES:
  `crate::runtime::methods::turn_model_step::run_model_backed_turn_step(runtime:
  &AgentRuntime, state: &mut RegularTurnLoopState, options: RunModelBackedTurnStepOptions)
  -> Result<ModelStepResult, RuntimeError>`. Lane t10's 30 files are YOURS now
  (`guard-manifest/lanes/t11.files`, 50 files).
- Your own lane after its fourth run: 11 files done, 2 done except gated items, 7 written and
  not compiled (`turn`, `turn_loop`, `microcompact`, `runtime_command_submit`,
  `runtime_command_active_loop`, `prompt_admission`, `target_continuation_loop`); 48 gates.
- Landed since then: lane t5's `usage_observability::{record_turn_usage_fact,
  record_model_usage_fact}`, `resume::to_schedule_state`, `compact_persistence` whole,
  `session_title` and `goal_summary_title` except their generation starts,
  `compact::estimate_current_model_input_tokens`; lane t8's `compact::microcompact` whole;
  the coordinator's `AutoCompactPolicyConfig.microcompact` field.
- STILL GATED ELSEWHERE, with agents on them now or next: lane t5 (running): the title
  generation starts, `helpers::compact::on_runtime::maybe_local_microcompact_runtime_entries`,
  the three entry points of `methods/compact.rs`, `initialize_mcp`, `plugin_reference`,
  `target::execute_target_continuation_command`,
  `dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started`. Lane t6
  (running): `prepare_runtime_provider_request`, the project memory functions,
  `register_mcp_tools`, the module `crate::plugin_reference`. Lane t13 (starts within the
  hour): `methods::rewind::execute_rewind_command`, the stable fork boundary. Lane t12 (starts
  within the hour): `subagent_messages::on_runtime::persist_subagent_message_command`.
  Re-read the tops of those STATUS.md files before every group: a gate written an hour ago
  may be void.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. Call sites that do not match the signatures that bind (ruling R-T5-15), found by lanes
   t5, t8 and t10: `turn_loop.rs` passes an undeclared `AutoCompactContext` (the function
   takes `&mut AutoCompactLoopContext`); `turn.rs` calls `execute_manual_compact` with 8
   arguments (the last three belong in `ManualCompactTail { abort_signal, input_id, model }`),
   ends `RecordTurnUsageFactInput` literals with `..default()` (the type has no `Default`:
   name `error` and `user_message_id`), builds `MaybeStartSessionTitleGenerationOptions` with
   two fields (add `..Default::default()`); `microcompact.rs` imports
   `helpers::local_microcompact` (it is `helpers::compact::on_runtime::
   maybe_local_microcompact_runtime_entries`, taking an input struct) and calls
   `AutoCompactPolicyConfig::from_compact`, which does not exist.
2. R-T10-11 (`lanes/t10/REQUESTS.md`): `ApplyExecutionSelectionFallbackInput.
   settle_for_model_fallback` becomes `&mut dyn FnMut(&mut RegularTurnLoopState, i64) ->
   Result<bool, RuntimeError>`, called with the state at the original's point; then in
   `turn_model_step.rs` (your file now) the early settlement call goes and the original order
   is back. In the same file the off-peak takeover branch is REMOVED under ruling R-T5-21
   (one comment line), not gated.
3. `turn_loop.rs` out of its wrapper: `run_regular_turn_loop` over
   `run_model_backed_turn_step`. A call that still waits (the automatic compaction, the
   microcompact helper) is gated as ONE STATEMENT under ruling R-T10-12. Its path and
   signature at the TOP of `lanes/t11/STATUS.md` the moment it compiles.
4. `turn.rs` (1,986 lines) in GROUPS, callee first, up to `execute_turn_command`. Your
   predecessor counted 148 errors with the wrapper off; most named callees that compile
   today. What still waits is gated as one statement (ruling R-T10-12) so that the gate does
   not climb to `execute_turn_command`.
5. `runtime_command_queue`: `enqueue_cancellable_runtime_command`, `enqueue_runtime_command`
   and the drain, each waiting callee gated as one statement; then `runtime_command_submit`,
   `runtime_command_active_loop`, `prompt_admission`, `target_continuation_loop` out of
   `mod waiting`, and `microcompact.rs` out of its wrapper when lane t5 lists its helper.
6. The three reactive compaction gates of `turn_model_step.rs` removed when lane t5 lists
   `reactive_compact_after_context_exceeded` (the gated body is already written against the
   real shapes).

## Rules

Those of `lanes/t11/BRIEF.md`, unchanged. Only your files and `lanes/t11/`. A callee of
another lane that does not compile is never a reason to stop or to leave a group wrapped.
Before you call something missing, open the file and look (grep, do not guess a path twice).
Every edit sequence is brace-balanced and re-read before a build; keep every file compiling
between groups (wrap what is not ready): three other agents build the same tree. A build
failure in a file of another lane is retried twice before it is reported. Where code settles
a race on threads the loser is cancelled before the result becomes visible; a test never
relies on thread start order. Every path a probe writes lies under `lanes/t11/scratch`. The
crate compiles when you stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: whether `run_regular_turn_loop`, `execute_turn_command` and `enqueue_runtime_command`
compile (path and signature each). Then the list of every gate left in the lane's 50 files
with its `WAITS ON`, the files still wrapped, deviations from one to one and why, requests,
and the counts of your last `ZC_LANE=t11 ./x test -p zc-core --lib runtime::` run.
