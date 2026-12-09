# Lane t11, sixth brief (2026-12-08): turn.rs, and nothing else until it compiles

Read first: `lanes/t11/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; the last sections: rulings R-T5-15, R-T5-21, R-T10-12), the top section of
`lanes/t11/STATUS.md` (the fifth run and its "Next run" list), the header of
`crates/zc-core/src/runtime/methods/turn.rs`, the tops of `lanes/t5/STATUS.md`,
`lanes/t6/STATUS.md` and `lanes/t13/STATUS.md` (what compiles there today), then this file.
Bind the lane with `./x claim t11` before the first edit; builds use `ZC_LANE=t11`.

## State you start from

Commit 535d713 = the fifth run: `crate::runtime::methods::turn_loop::run_regular_turn_loop(
runtime: &AgentRuntime, state: &mut RegularTurnLoopState) -> Result<(), RuntimeError>`
COMPILES over the model step. `turn.rs` (2,020 lines; the original `turn.ts`) is still
wrapped in `mod turn_body`; its call sites were corrected inside the wrapper, uncompiled.
The enqueue and the drain of `runtime_command_queue` are gated. 56 gates stand in the lane's
50 files.
Beside you: lane t5 (the drain's callees `target::execute_target_continuation_command` and
`dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started`, then
`initialize_mcp`, the active compaction and its three entry points) and lane t13
(`methods::rewind::execute_rewind_command`, the stable fork boundary). Not started: the
module `crate::plugin_reference` (lane t6 next) and lane t12's
`persist_subagent_message_command`. Re-read the STATUS tops before every group.

## Work. Start with turn.rs at once; do not survey the lane.

1. `turn.rs` out of `mod turn_body`, in GROUPS, callee first, in your predecessor's order:
   the helpers and the two reminder injections; `handle_turn_failure`; `execute_turn_main`;
   `execute_turn_body` and the heartbeat thread; `execute_turn_command`; `execute_turn`.
   A call of a function that is still gated elsewhere (the rewind command, the stable fork
   boundary, the plugin reference reminder, the manual compaction) is gated as ONE STATEMENT
   under ruling R-T10-12, with what the code does while the statement is absent, so that no
   gate climbs to `execute_turn_command`. The heartbeat runs on a named `zc_rt` thread that
   holds a `Weak` of the runtime and proves its end. Path and signature of
   `execute_turn_command` at the TOP of `lanes/t11/STATUS.md` the moment it compiles.
2. `runtime_command_queue`: `enqueue_cancellable_runtime_command`, `enqueue_runtime_command`
   and the drain out of their gates; each callee that still waits is one statement gate.
   Path and signature of `enqueue_runtime_command` at the top of STATUS.md: lane t5's
   `enqueue_background_task_notification` and `create_workflow_blocked_reminder`, lane t6's
   `initialize_runtime_tooling` and lane t12's `enqueue_subagent_message` wait on it.
3. If context remains: `control_only_turn::record_external_user_prompt` out of its gate (the
   title generation compiles); `runtime_command_submit`, `prompt_admission`,
   `target_continuation_loop` out of `mod waiting`; the two local protocol error conversions
   of `model.rs` and `sample_model.rs` replaced by lane t5's `From<ModelProtocolError>`; every
   statement gate of the lane re-checked against the tree and removed where its callee landed.

## Rules

Those of `lanes/t11/BRIEF.md`, unchanged. Only your files and `lanes/t11/`. A callee of
another lane that does not compile is never a reason to stop or to leave a group wrapped.
Before you call something missing, open the file and look (grep, do not guess a path twice).
Every edit sequence is brace-balanced and re-read before a build; keep the file compiling
between groups (what is not ready stays inside the wrapper): two other agents build the same
tree. A build failure in a file of another lane is retried twice before it is reported; your
own files are judged by `./x mine`. Where code settles a race on threads the loser is
cancelled before the result becomes visible; a test never relies on thread start order. Every
path a probe writes lies under `lanes/t11/scratch`. The crate compiles when you stop; every
file you leave is formatted (`./x fmt-mine`).

## Report format

First: whether `execute_turn_command`, `execute_turn` and `enqueue_runtime_command` compile
(path and signature each). Then every statement gate in `turn.rs` and in the queue with its
`WAITS ON`, what is still wrapped, deviations from one to one and why, requests, and the
counts of your last `ZC_LANE=t11 ./x test -p zc-core --lib runtime::` run (or, if the shared
tree did not build, the diagnostics count of `./x mine` for your files).
