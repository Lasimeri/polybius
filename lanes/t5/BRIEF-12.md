# Lane t5, twelfth brief (2026-12-08): the drain's callees, then the last gate of the compaction path

Read first: `lanes/t5/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; rulings R-T5-15, R-T5-21 and R-T10-12 in its last sections), the top section of
`lanes/t5/STATUS.md` (the fourteenth run), the top of `lanes/t6/STATUS.md` (what landed
there), then this file. Bind the lane with `./x claim t5` before the first edit; builds use
`ZC_LANE=t5`.

## State you start from

Commit d82b055 = the fourteenth run: the title generation compiles (ruling R-T5-21), the
local microcompact helper compiles, every compaction callee in your own files compiles.
`compact_active::on_runtime::compact_active_conversation` is written and waits on
`methods::mcp::initialize_mcp` ALONE; the three entry points of `methods/compact.rs` wait on
it. 12 skeletons are left in the lane. A lane t11 agent runs beside you and unwraps the turn
loop, `turn.rs` and the command queue; it holds statement gates on everything named below.

## Work, in this order. Stop and report at a finished item when your context has grown large.

1. THE DRAIN'S CALLEES, deferred three runs, no wait on any other lane:
   `methods/target.rs::execute_target_continuation_command` out of `mod waiting` (with
   `target-completion-verification.ts`, 405 lines, and its telemetry file, 37 lines, written
   whole if it calls them), and `methods/dynamic_workflow_blocked_reminder.rs` out of its
   `mod unverified` (`note_workflow_reminder_command_started`). Path and signature of each at
   the TOP of `lanes/t5/STATUS.md` the moment it compiles: lane t11's
   `enqueue_runtime_command` waits on them.
2. `methods/mcp.rs`: `initialize_mcp` and the four functions gated with it, against lane t6's
   `crate::mcp::index::register_mcp_tools` (R-T5-13; check the top of `lanes/t6/STATUS.md`
   and the file itself: if it is not there yet, do item 4 first and come back). Then
   `compact_active_conversation` out of its gate (its gate comment lists every name fix), then
   `execute_manual_compact`, `auto_compact_if_needed` and
   `reactive_compact_after_context_exceeded` in `methods/compact.rs`. Signatures at the top
   of STATUS.md: these are the last gates of the model step and of the turn loop.
3. `methods/plugin_reference.rs` out of its gate when lane t6 lists the module
   `crate::plugin_reference`.
4. A test of the summary model path: a scripted `Model` that produces a stream, the folded
   result pinned by a probe of the original.
5. R-T11-3 (`lanes/t11/REQUESTS.md`): the trait declarations `begin_active_turn` and
   `reserve_turn_start` in `runtime/internal_methods.rs` return `Result<_, RuntimeError>`.
6. The remaining skeletons in bulk, largest first (`dynamic_workflow_run_settings` 397,
   `dynamic_workflow_run_start` 325, `workspace_generate_text` 275,
   `dynamic_workflow_run_progress` 203, `dynamic_workflow_run_hole_notification` 148,
   `dynamic_workflow_run_settings_turn` 123, `permission_full_access` 110,
   `dynamic_workflow_run_track` 45, `background_bash_output` 12), the rest of `config`, the
   usage facts, and LAST `methods/index.rs`.

## Rules

Those of `lanes/t5/BRIEF.md` and of the ninth brief, unchanged, with its section on the knot
at the end. A callee of another lane that does not compile is never a reason to stop: gate
in the smallest unit (one statement where a function gate would climb to an entry point,
ruling R-T10-12), take the next item. Code that was written gated and never type-checked
needs name fixes at un-gating: fix them against the files as they are. Every edit sequence is
brace-balanced and re-read before a build; keep every file compiling between edit groups; a
build failure in a file of another lane is retried twice before it is reported. Every path a
probe writes lies under `lanes/t5/scratch`. The crate compiles when you stop; every file you
leave is formatted (`./x fmt-mine`).

## Report format

Per item 1 to 6: what compiles (path and signature), what is gated and on what exactly, what
is not done. Whether `execute_target_continuation_command`,
`note_workflow_reminder_command_started`, `initialize_mcp`, `compact_active_conversation`
and the three entry points of `methods/compact.rs` compile. The count of skeletons left.
Deviations from one to one and why, requests, and the counts of your last
`ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::` run.
