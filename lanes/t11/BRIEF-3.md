# Lane t11, third brief (2026-12-08): the seven unwritten files, then the unwrapping

Read first, in this order: `lanes/t11/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t11/STATUS.md` whole (the record of two runs: the signatures that
compile, every `WAITS ON`, which callee paths in `turn.rs` are unchecked guesses),
`lanes/t11/REQUESTS.md`, the tops of `lanes/t10/STATUS.md`, `lanes/t5/STATUS.md` and
`lanes/t7/STATUS.md` (what compiles there today: re-read them before every unwrap), then this
file. Bind the lane with `./x claim t11` before the first edit; builds use `ZC_LANE=t11`.

## State you start from

- Commit e9b1af8. `steering.rs` (2,385 Rust lines, all 33 functions of the original) is
  written whole; its first group compiles (`emit_model_selected`, `release_turn_start`,
  `reserve_turn_start`, `begin_active_turn`, `finish_active_turn`, `create_pending_input_id`,
  `reject_turn_steer`, `set_queue_auto_drain`, `complete_external_queue_drain`,
  `set_followup_mode`); 58 gates remain in it, `steer_turn` among them. `turn.rs` (1,987 Rust
  lines) is written whole and wrapped; the paths of its callees are guesses.
- Written and not compiled: `runtime_command_submit`, `runtime_command_active_loop`,
  `prompt_admission` (inside `mod waiting`), `runtime_reminder_persistence`, `microcompact`.
  Done except gated items: `runtime_command_queue`, `goal_state_reminder`,
  `target_continuation_loop`.
- NOT WRITTEN, 1,500 lines of the original: `turn_execution_fallback` (292), `turn_loop`
  (277), `control_only_turn` (259), `turn_stop` (237), `browser_turn_screenshot` (209),
  `hooks` (160), `turn_guide_drain` (66); and the runtime's function beside the screen's code
  in `turn_output_token_continuation.rs` (inner module `on_runtime`).
- R-T11-3 (the two trait signatures) and the `get_mode` shape are with lane t5, which is
  running: watch the top of its STATUS.md.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The seven unwritten files FIRST, in bulk, each written whole in one pass and wrapped:
   `turn_loop`, `turn_execution_fallback`, `control_only_turn`, `turn_stop`, `hooks`,
   `browser_turn_screenshot`, `turn_guide_drain`; then the `on_runtime` function of
   `turn_output_token_continuation.rs`. After this step no file of the lane is a skeleton.
2. The next groups of `steering.rs`, callee first, ending with `steer_turn` (lane t6's runtime
   tooling waits on it). A function whose callee in another lane does not compile stays gated;
   re-read the other lanes' STATUS tops first, much has landed since those gates were written.
3. `control_only_turn::run_control_only_turn_command` (the drain waits on it), then
   `runtime_command_submit`, `runtime_command_active_loop`, `prompt_admission` out of their
   `mod waiting` as far as they compile.
4. `turn.rs` in groups: first correct the guessed callee paths against the files as they are
   now (grep, do not guess twice), then unwrap group by group up to `execute_turn_command`.
   Then un-gate `enqueue_runtime_command` and the drain as far as their callees allow.
5. Tests as the first brief says: a pure function live, a function over the runtime inside
   `#[cfg(any())]` with `WAITS ON: AgentRuntime::new`, every value pinned by a probe today.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item. Before
you call something missing, open the file and look.

## Report format

As the first brief. Say first how many of the 20 files are done, done except gated items,
written and not compiled, and not written; and whether `steer_turn`,
`run_control_only_turn_command`, `execute_turn_command` and `enqueue_runtime_command` compile.
