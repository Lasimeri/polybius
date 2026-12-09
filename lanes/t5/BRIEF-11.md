# Lane t5, eleventh brief (2026-12-08): un-gate the titles, the compaction helpers, the drain's callees

Read first: `lanes/t5/BRIEF.md` (the rules), `lanes/RUNTIME-CYCLE-2026-12-07.md` (in-place
gating; ruling R-T5-15; the last section, RULING R-T5-21, the answer to your predecessor's
question), the top section of `lanes/t5/STATUS.md` (the thirteenth run), the tops of
`lanes/t8/STATUS.md` and `lanes/t6/STATUS.md` (what landed there), then this file. Bind the
lane with `./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

Commit d20cacb = the thirteenth run: `resume::to_schedule_state`,
`usage_observability::record_model_usage_fact`, `compact_persistence.rs` whole compile;
`compact_active::on_runtime::compact_active_conversation` and
`plugin_reference::inject_plugin_reference_reminder_from_turn` are written whole and gated.
12 skeletons are left in the lane (94 files). A lane t6 agent runs beside you and delivers
`prepare_runtime_provider_request`, `reset_project_memory_recall`, `mcp::index::
register_mcp_tools` and the module `crate::plugin_reference`, in that order; re-read the top
of `lanes/t6/STATUS.md` before every item.

## Work, in this order. Stop and report at a finished item when your context has grown large.

1. Ruling R-T5-21 applied: `title_generation_sidecar::retain_title_model_context` is ported
   WITHOUT its off-peak branch (one comment line naming the ruling), then
   `generate_title_candidate`, the three `maybe_start_*` functions of `session_title.rs` and
   `goal_summary_title::maybe_start_goal_summary_title_generation` out of their gates. Lane
   t11's `control_only_turn::record_external_user_prompt` and `turn.rs` wait on them.
2. `helpers::compact::on_runtime::maybe_local_microcompact_runtime_entries` out of its gate:
   lane t8's `crate::compact::microcompact::maybe_local_microcompact_messages` exists now
   (generic over `LocalMicrocompactMessage`); match the type names your predecessor guessed;
   a test pinned by a probe. Lane t11's `methods/microcompact.rs` waits on it.
3. What `compact_active_conversation` waits on IN YOUR OWN FILES: the runtime-shaped forms of
   the selection functions (`helpers/compact_selection.rs`: the parameter
   `use_mid_conversation_system`), `select_persisted_compact_tail` reading the session store,
   and the summary request over the runtime's `Model` (`compact_summary_model_request.rs`: a
   `CompactSummaryModel` implementation for it). Inherited-file rule: the screen's code, its
   signatures and its tests stay; one core, the runtime's entry points beside it. Then
   un-gate `compact_active_conversation` as far as lane t6 has landed its two callees, and
   after it the three entry points of `methods/compact.rs`.
4. `mcp.rs`: `initialize_mcp` and the four functions gated with it, as soon as lane t6 lists
   `register_mcp_tools` (R-T5-13). Then `plugin_reference.rs` out of its gate when the module
   `crate::plugin_reference` has landed.
5. The drain's callees (item 2 of the ninth brief): `target::execute_target_continuation_command`
   out of `mod waiting` (with `target_completion_verification.ts` 405 lines and its telemetry
   file if it calls them) and `dynamic_workflow_blocked_reminder.rs` out of its wrapper
   (`note_workflow_reminder_command_started`).
6. R-T11-3, then the open items 4 to 6 of the ninth brief.

## Rules

Those of `lanes/t5/BRIEF.md` and of the ninth brief, unchanged, with its section on the knot
at the end. A callee of another lane that does not compile is never a reason to stop: gate
the calling function in place with `WAITS ON: <path>`, take the next item. Gated code that was
never type-checked needs name fixes at un-gating: expect them, fix them against the files as
they are (grep, do not guess a path twice). Every edit sequence is brace-balanced and re-read
before a build; keep every file compiling between edit groups; a build failure in a file of
another lane is retried twice before it is reported. Every path a probe writes lies under
`lanes/t5/scratch`. The crate compiles when you stop; every file you leave is formatted.

## Report format

Per item 1 to 6: what compiles (path and signature), what is gated and on what exactly, what
is not done. Whether the three entry points of `methods/compact.rs` compile. The count of
skeletons left. Deviations from one to one and why, requests, and the counts of your last
`ZC_LANE=t5 ./x test -p zc-core --lib -- runtime:: agent::` run.

## Addendum (2026-12-08, after lane t10's seventh run)

- Request of lane t10: `impl From<ModelProtocolError> for RuntimeError` in `runtime/types.rs`
  (name `ModelProtocolError`, message, code and context kept, as the original rethrows the
  same object). `methods/model.rs` and `methods/sample_model.rs` each carry a local
  conversion today; they drop it once yours compiles. Do it with item 1. A field or variant
  added to `RuntimeError` or `ThrownError` is measured on the WHOLE workspace
  (`./x clippy` for every crate that uses the type): an inline map there once produced 292
  `result_large_err` errors; box what is large.
- Lane t10 compiles whole now except `turn_model_step.rs`, whose last gated call will be
  `methods::compact::reactive_compact_after_context_exceeded`: item 3 of this brief is what
  the model step waits on.
