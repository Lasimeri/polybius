# Lane t5, tenth brief (2026-12-08): what the gated turn functions wait on in the lane

Read first: `lanes/t5/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15), the top section of `lanes/t5/STATUS.md` (your predecessor's twelfth
run: what compiles, what is gated and on what), `lanes/t5/BRIEF-9.md` (its items 2 to 6 are
still open), then this file. Bind the lane with `./x claim t5` before the first edit; builds
use `ZC_LANE=t5`.

## State you start from

- Commit a2c50b2 = the twelfth run: `methods/compact.rs` written whole (its three entry
  points gated), `session_title` and `goal_summary_title` done except the generation starts,
  `compact_log_context`, `usage_observability::record_turn_usage_fact` and the title
  sidecar's text helpers compile; `helpers::compact::on_runtime::
  maybe_local_microcompact_runtime_entries` written, gated on lane t8.
- THE LANE IS SMALLER NOW: the rewind and fork family (`methods/rewind`, `rewind_message`,
  `file_rewind`, `session_fork`, `stable_fork_boundary`, `workspace_checkpoints`,
  `helpers/rewind`, `workspace_checkpoint_persistence`, `workspace_fork`) belongs to the new
  lane t13. They are no longer your files.
- Lanes t10 (the model step) and t8 (blockers) run beside you now; lanes t11 and t13 follow.

## Work, in this order. Each item names what un-gates when it compiles. Stop and report at a
## finished item when your context has grown large.

1. `usage_observability::record_model_usage_fact` (`methods/usage-observability.ts` line 56).
   Its input type is the ORIGINAL's, field for field; the three call sites (your sidecar, lane
   t10's `turn_model_step_usage.rs` and `sample_model.rs`, which disagree with each other
   today) adapt to it, not the reverse. Path, signature and the input struct at the TOP of
   `lanes/t5/STATUS.md` the moment it compiles (lane t10 reads it). Then
   `title_generation_sidecar::generate_title_candidate` out of its gate.
2. `OffPeakRuntimeExecution.authority` (`runtime/off-peak/runtime.ts` lines 143, 185, 205:
   an `OffPeakTicketAuthority` with `createBinding`): the Rust struct in
   `runtime/off_peak/runtime.rs` (your file) lacks the field. Add it as the original has it;
   measure every user of the struct (`./x mine`, `./x mine -p polybius` 0 errors). Then
   `retain_title_model_context`, the three `maybe_start_*` functions of `session_title.rs`
   and `maybe_start_goal_summary_title_generation` out of their gates.
3. THE BLOCKER OF THE COMPACTION PATH: `compact_active::on_runtime::
   compact_active_conversation` (`methods/compact-active.ts`, 783 lines). The file holds
   1,169 Rust lines of the screen's working code, which reaches its host through a trait: that
   code, its signatures and its tests stay. The runtime's function is added in the inner
   module `on_runtime`, reaching the existing core where the logic is the same (if the
   original's `this` maps onto that host trait, implement the trait for the runtime; never a
   second copy of the logic). `compact-persistence.ts` (381 lines, a one-line skeleton today)
   is written whole in the same pass. Then the three entry points of `methods/compact.rs`
   (`execute_manual_compact`, `auto_compact_if_needed`,
   `reactive_compact_after_context_exceeded`) out of their gates: the turn loop, the model
   step and `turn.rs` wait on them.
4. `plugin-reference.ts` (150 lines) whole: `turn.rs` calls it.
5. `helpers::compact::on_runtime::maybe_local_microcompact_runtime_entries` out of its gate as
   soon as lane t8's `crate::compact::microcompact::maybe_local_microcompact_messages`
   compiles (exact names at the top of `lanes/t8/STATUS.md`; the type names your predecessor
   wrote are guesses and are matched now), with a test pinned by a probe.
6. Items 2 to 6 of the ninth brief, in its order: `target::execute_target_continuation_command`
   and `dynamic_workflow_blocked_reminder` out of their gates (the drain of lane t11 waits on
   both), R-T11-3, the tests over the session store fake, the remaining skeletons
   (`dynamic_workflow_run_*`, `workspace_generate_text`, `target_completion_verification`,
   `permission_full_access`, `background_bash_output`), the rest of `config`, and LAST
   `methods/index.rs`.

## Rules

Those of `lanes/t5/BRIEF.md` and of the ninth brief, unchanged, with its section on the knot
at the end. A callee of another lane that does not compile is never a reason to stop: gate
the calling function in place with `WAITS ON: <path>`, write the request, take the next item.
Before you call something missing, open the file and look. Every edit sequence is
brace-balanced and re-read before a build; a build failure in a file of another lane is
retried twice before it is reported. Every path a probe writes lies under `lanes/t5/scratch`.
The crate compiles when you stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

Per item 1 to 6: what compiles (path and signature), what is gated and on what, what is not
done. The count of skeletons left in the lane. Every place where one to one could not be kept
and why, requests, and the counts of your last
`ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::` run.
