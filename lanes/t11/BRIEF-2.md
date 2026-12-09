# Lane t11, second brief (2026-12-08): steering and the turn, written whole

Read first, in this order: `lanes/t11/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t11/STATUS.md` whole (your predecessor's record: what compiles, what is
gated on what, which names in the gated code are unchecked guesses), `lanes/t11/REQUESTS.md`,
the tops of `lanes/t10/STATUS.md`, `lanes/t5/STATUS.md` and `lanes/t7/STATUS.md` (what compiles
there today), then this file. Bind the lane with `./x claim t11` before the first edit; builds
use `ZC_LANE=t11`.

## State you start from

- Commit f794436 (your predecessor's first run): `runtime_command_queue.rs` is written whole;
  four of its functions compile (`has_active_or_queued_turn_work`,
  `acquire_foreground_promotion_lease`, `stop_active_foreground_execution`,
  `get_active_foreground_execution_id`); `enqueue_runtime_command` and the drain are gated.
  `runtime_command_submit`, `runtime_command_active_loop`, `prompt_admission`,
  `target_continuation_loop` are written and gated; `interaction_auto_resolution` is done;
  `goal_state_reminder` is partly live (1 test); `runtime_reminder_persistence` and
  `microcompact` are written and wrapped.
- NOT WRITTEN, 3,900 lines of the original: `steering` (1,445), `turn` (1,155),
  `turn_execution_fallback` (292), `turn_loop` (277), `control_only_turn` (259), `turn_stop`
  (237), `browser_turn_screenshot` (209), `hooks` (160), `turn_guide_drain` (66); and the
  runtime's function beside the screen's code in `turn_output_token_continuation.rs`.
- The drain of the command queue waits on three functions of YOURS that are in those unwritten
  files: `turn::execute_turn_command`, `steering::release_turn_start`,
  `control_only_turn::run_control_only_turn_command`. Lane t6's runtime tooling waits on
  `steering::steer_turn`. They are why the runtime cannot be constructed yet.
- R-T11-1 (the steer input lacks `tool_disallowlist` and the runtime's attachments) is with
  the coordinator, who owns the contracts file: write against the shape you asked for and gate
  in place the lines that need it with `WAITS ON: R-T11-1`. R-T11-2 (four callees of lane t5)
  is in lane t5's brief.
- Beside you: lane t10 (the model and the model step of a turn; `create_runtime_model`,
  `persist_runtime_model_selection` and `create_turn_model` compile, the model step itself is
  being written) and lane t5 (context, the constructor's callees).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. THE TWO LARGE FILES FIRST, while your context is fresh, each written WHOLE in one pass and
   wrapped in `#[cfg(any())] mod unverified { ... }`: `steering.rs`, then `turn.rs`. Read the
   original in parts of 300 to 400 lines and write as you read; do not survey first. Every
   function, every branch, the original's order, the promise rule on every await. Your
   predecessor wrote 11 small files and reached neither of these.
2. The other seven, in bulk and wrapped: `control_only_turn`, `turn_stop`, `turn_loop`,
   `turn_execution_fallback`, `turn_guide_drain`, `hooks`, `browser_turn_screenshot`; then the
   runtime's function in `turn_output_token_continuation.rs` (inner module `on_runtime`).
3. Unwrap, callee first, one file at a time, a large file in groups; what calls a function
   that does not compile yet is gated in place with `WAITS ON: <path>`. Start with what the
   drain waits on: `release_turn_start`, `run_control_only_turn_command`,
   `execute_turn_command`; then `steer_turn`. Their paths and signatures at the top of
   STATUS.md the moment they compile.
4. Tests as the first brief says: a pure function live, a function over the runtime inside
   `#[cfg(any())]` with `WAITS ON: AgentRuntime::new`, every value pinned by a probe today.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item.

## Report format

As the first brief. Say first how many of the 20 files are done, done except gated items,
wrapped, and not written, and whether `steering.rs` and `turn.rs` are written whole.
