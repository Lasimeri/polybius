# Lane t10, seventh brief (2026-12-08): the last five wrapped files, up to the model step

Read first: `lanes/t10/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15), the top section of `lanes/t10/STATUS.md` (your predecessor's sixth
run), the top section of `lanes/t5/STATUS.md` (what compiles in the runtime lane today and
the list "Requests to lane t11", whose second point concerns YOUR `turn_model_step.rs`), then
this file. Bind the lane with `./x claim t10` before the first edit; builds use `ZC_LANE=t10`.

## State you start from

- Commit 9d79461 = the sixth run: 24 of 30 files done, 1 done except one gated item
  (`turn_model_step_usage::record_main_turn_model_usage`), 5 still wrapped: `model.rs` (842
  lines), `sample_model.rs` (280), `turn_tools.rs` (532), `streaming_tool_coordinator.rs`
  (954), `turn_model_step.rs` (1,324). `run_model_backed_turn_step` does not compile; lane
  t11's turn loop waits on it.
- A lane t5 agent runs BESIDE you and writes, in this order, what your files wait on:
  `methods::resume::to_schedule_state(runtime, &ToolSchedule) -> ToolScheduleState`
  (R-T10-10), `methods::usage_observability::record_model_usage_fact` (its input type will be
  the ORIGINAL's, field for field: your two call sites in `turn_model_step_usage.rs` and
  `sample_model.rs` disagree with each other today and both adapt to it), then the compaction
  entry points of `methods/compact.rs`. Re-read the top of `lanes/t5/STATUS.md` before every
  group: a gate written an hour ago may be void.
- Known mismatch (found by lane t5): `turn_model_step.rs` passes a
  `ReactiveCompactAfterContextExceededOptions`, which exists nowhere. The free function
  `methods::compact::reactive_compact_after_context_exceeded` takes
  `&mut ReactiveCompactLoopContext`, exactly as the trait in `internal_turn_methods.rs`
  declares it (ruling R-T5-15: the trait signature binds). Correct the call site.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `model.rs` out of its wrapper, in groups, callee first (R-T10-5 is done:
   `RunModelTextRequestOptions.events` is `Arc<Mutex<Vec<SessionEvent>>>`).
2. `sample_model.rs`; the call of `record_model_usage_fact` is gated in place until lane t5
   lands it, then un-gated in the same run if it has landed.
3. `turn_tools.rs`: everything compiles except what calls `to_schedule_state`; un-gate that
   as soon as the top of `lanes/t5/STATUS.md` lists it.
4. `streaming_tool_coordinator.rs` in groups.
5. `turn_model_step.rs` in groups, callee first, up to `run_model_backed_turn_step`. Its path
   and signature at the TOP of `lanes/t10/STATUS.md` the moment it compiles. A callee that is
   still gated in another lane (the compaction entry points, for example) is gated in place
   in the smallest function that can carry it, with `WAITS ON: <path>`; it is never a reason
   to leave a group wrapped.
6. `turn_model_step_usage::record_main_turn_model_usage` out of its gate when
   `record_model_usage_fact` compiles; the three gates of `context_usage.rs` re-checked.

## Rules

Those of `lanes/t10/BRIEF.md`, unchanged. Only your files and `lanes/t10/`. A callee of
another lane that does not compile is never a reason to stop. Before you call something
missing, open the file and look (grep, do not guess a path twice). Every edit sequence is
brace-balanced and re-read before a build: your predecessor's mid-edit state of
`streaming_recovery.rs` broke the build of the shared tree three times for another lane, so
keep a file compiling between edit groups (wrap what is not ready). A build failure in a file
of another lane is retried twice before it is reported. Where code settles a race on threads
the loser is cancelled before the result becomes visible; a test never relies on thread start
order. Every path a probe writes lies under `lanes/t10/scratch`. The crate compiles when you
stop; every file you leave is formatted (`./x fmt-mine`).

## Report format

First: how many of the 30 files are done, done except gated items, still wrapped; whether
`run_model_backed_turn_step` compiles, and if not, the exact list of gated callees it waits
on. Then paths and signatures of what compiles, deviations from one to one and why, requests,
and the counts of your last `ZC_LANE=t10 ./x test -p zc-core --lib -- runtime:: model::` run.
