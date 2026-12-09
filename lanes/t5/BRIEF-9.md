# Lane t5, ninth brief (2026-12-08): the skeletons the turn waits on, then the rest

Read first: `lanes/t5/BRIEF.md` (the rules, what one to one means), `lanes/RUNTIME-CYCLE-2026-12-07.md`
(in-place gating; the ruling R-T5-15 in its last section), the top two sections of
`lanes/t5/STATUS.md`, `lanes/t5/BRIEF-8.md` with its addendum (its items 2 and 3 are still
open and are repeated below), then this file. Bind the lane with `./x claim t5` before the
first edit; builds use `ZC_LANE=t5`.

## State you start from

- Commit bae20b3 = your predecessor's eleventh run: the context builder knot is solved,
  `ensure_context_initialized`, `rebuild_context_prefix`, the notification batch persist and
  the session store fake compile. 26 runtime tests wait gated on `AgentRuntime::new`.
- Lane t5 holds 25 files that are still skeletons (1 to 10 Rust lines; 8,411 lines of the
  original). Lanes t11 (the turn) and t10 (the model step) run BESIDE you now, in the same
  working tree, and read the top of your STATUS.md before every group they unwrap.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. THE SIX SKELETONS `turn.rs` AND `control_only_turn.rs` CALL, FIRST. Each written whole in
   one pass (read the original in parts of 300 to 400 lines and write as you read; do not
   survey first), largest first, then compiled callee first:
   `methods/compact.ts` (468 lines), `methods/session-title.ts` (419), `methods/rewind.ts`
   (391; `execute_rewind_command` is what `turn.rs` imports; the Rust file holds 10 lines
   today: look at them first), `methods/goal-summary-title.ts` (296),
   `methods/stable-fork-boundary.ts` (155; 5 Rust lines today), `methods/plugin-reference.ts`
   (150). Their own callees among your skeletons (`compact_persistence` 381,
   `title_generation_sidecar` 341, `workspace_generate_text` 275, `compact_log_context` 23)
   are written in the same pass when a function of the six calls them.
   The moment a function of these compiles, its path and signature go to the TOP of
   `lanes/t5/STATUS.md` (lane t11 un-gates from that list).
2. What the command queue's drain waits on in your files:
   `methods/target.rs::execute_target_continuation_command` out of its gate (with
   `target_completion_verification.ts` 405 and its telemetry file 37, if it calls them), and
   `methods/dynamic_workflow_blocked_reminder.rs` out of its `mod unverified`
   (`note_workflow_reminder_command_started` is inside).
3. R-T11-3 (`lanes/t11/REQUESTS.md`): the trait declarations `begin_active_turn` and
   `reserve_turn_start` in `runtime/internal_methods.rs` return `Result<_, RuntimeError>`
   as the original throws there (lane t11's free functions already do). Measure the callers
   in the whole workspace before and after (`./x mine`, and `./x mine -p polybius` 0 errors).
4. The tests over the session store fake that the eighth brief left: `persist_*`,
   `append_event`, the target accounting, `runtime_command_generation.rs` (a probe row with a
   branch generation). A test over a constructed runtime stays inside `#[cfg(any())]` with
   `WAITS ON: AgentRuntime::new`; every expected value from `lanes/t5/runtime_tests_probe.ts`
   run today.
5. The remaining skeletons in bulk, largest first, each whole and wrapped, then unwrapped in
   groups: `session_fork` (1,498), `rewind_message` (740), `file_rewind` (717),
   `dynamic_workflow_run_settings` (397), `workspace_checkpoints` (357),
   `dynamic_workflow_run_start` (325), `dynamic_workflow_run_progress` (203),
   `dynamic_workflow_run_hole_notification` (148), `dynamic_workflow_run_settings_turn` (123),
   `permission_full_access` (110), `dynamic_workflow_run_track` (45),
   `background_bash_output` (12). A file of 5 to 10 Rust lines may hold a working re-export
   the screen uses: it stays, additions go beside it.
6. The rest of `config`, the usage facts, and LAST `methods/index.rs` (the three traits by
   one-line delegation, ruling R-T5-15).

## The knot at the end (know it, do not cut it)

`AgentRuntime::new` calls `create_default_subagent_port` (lane t12), which builds a child with
`AgentRuntime::new`; the tooling closures call `steer_turn` and the command queue. In Rust all
of these compile together or not at all. Every lane therefore keeps the call of a still gated
function inside the smallest function that can carry it and gates only that one. No stand-in,
no placeholder body, no second constructor.

## Rules

Those of `lanes/t5/BRIEF.md` and of the eighth brief, unchanged. A callee of another lane that
does not compile is never a reason to stop or to leave a file unwritten: gate the calling
function in place with `WAITS ON: <path>`, write the request, take the next item. Before you
call something missing, open the file and look. Unwrap in groups; every edit sequence is
brace-balanced and re-read before a build; a build failure in a file of another lane is
retried twice (another agent is mid-edit) before it is reported. The crate compiles when you
stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: which of the six files of item 1 compile whole, which are done except gated items,
which are written and not compiled. Then items 2 to 6 the same way, the count of skeletons
left, every place where one to one could not be kept and why, requests, and the counts of
your last `ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::` run.
