# Lane t5, eighth brief (2026-12-08): the context builder, then the rest of the seventh brief

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section
whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole, `lanes/t5/BRIEF.md` (its rules bind you),
`lanes/t5/BRIEF-4.md` section "State you start from" (THE RULE FOR THE INHERITED FILES),
`lanes/t5/BRIEF-7.md` (items 3, 4 and 5 are still open and are part of this brief),
`lanes/t5/STATUS.md` (the top section "TENTH RUN", the file table, section 2 the promise
rule), your request R-T5-12 in `lanes/t5/REQUESTS.md`, then this file. Bind the lane with
`./x claim t5`; builds use `ZC_LANE=t5`.

## State you start from

- Commit 3459378 (the tenth run): `get_tools`, the three prompt persist functions and the
  project memory root loader compile; 19 tests over a constructed runtime stand gated beside
  the code, built on `test_support::test_runtime(config)` of `agent_runtime.rs`. 267 tests of
  `runtime::` and `agent::`.
- Three functions of `context.rs` are still gated (`create_context_builder_from_snapshot`,
  `ensure_context_initialized`, `get_skill_catalog`), and behind them
  `persist_background_task_notification_batch` and its command form, the command queue's drain
  (lane t11) and the workflow reminder. They waited on your request R-T5-12 to the idle lane
  t3. The coordinator's answer is ownership: `context/builder.rs` (527 lines),
  `context/types.rs` (304) and `subagent/context_builder.rs` (438) are YOURS now (103 files in
  your list). All three hold working code the installed program's screen calls
  (`crates/polybius/src/chat_session.rs`, `chat_subagent.rs`): THE RULE FOR INHERITED FILES
  holds. Measured before the move: `ContextBuilderConfig` is built by a literal in exactly two
  places, its own constructor in `types.rs` (line 266) and your gated code in
  `methods/context.rs`; the screen calls the constructor. So new FIELDS on that struct break
  nothing outside your files as long as the constructor's signature stays and gives them the
  original's defaults.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. R-T5-12, the four pieces, each as the original has it:
   - `ContextBuilderConfig` gains `agent_profiles` (`config.subagents?.profiles`) and
     `compact`, with the original's defaults in the existing constructor;
   - `ContextBuilder::set_tool_registry(&mut self, Arc<dyn ToolRegistry>)` (`setToolRegistry`);
   - one value for "the context builder the runtime holds": the original's
     `createContextBuilderFromSnapshot` returns either builder behind one interface. Prefer an
     enum in YOUR runtime types (`Main(ContextBuilder)` / `Subagent(SubagentContextBuilder)`)
     with the interface's methods delegating, so that neither of the screen's two types
     changes shape; if the original's interface makes a trait the truer port, say why;
   - `From<WorkflowActorConfig> for WorkflowActorContext` (or the function the original has).
   Then un-gate `create_context_builder_from_snapshot`, `ensure_context_initialized`,
   `get_skill_catalog`, `rebuild_context_prefix`, `persist_background_task_notification_batch`
   and its command form. Their paths and signatures at the top of STATUS.md: lanes t11 and t12
   un-gate from that list. After each inherited file: `./x mine -p polybius` shows 0 errors
   and the file's own tests pass.
2. Tests for what item 1 un-gated, in the manner of the tenth run (gated on the constructor,
   values from `lanes/t5/runtime_tests_probe.ts`, extended); and the two gaps the tenth run
   named: `runtime_command_generation.rs` (a probe row with a branch generation) and the
   functions that need a session-store fake (`persist_*`, `append_event`, the target
   accounting): write the fake once in `test_support`.
3. Items 3, 4 and 5 of BRIEF-7, in that order: the rest of the configuration functions and the
   two usage facts; `methods/index.rs` whole and wrapped; the lane's skeletons in bulk,
   largest first.

A callee of another lane that does not compile is never a reason to stop or to leave a file
unwritten: gate the calling function in place, write the request, take the next item. Before
you call something missing, open the file and look.

## Rules

Those of `lanes/t5/BRIEF.md`, BRIEF-4 and BRIEF-7, unchanged.

## Report format

First which of the four pieces of R-T5-12 compile and which functions were un-gated. Then the
tests written per file, per file its state, every place where one to one could not be kept and
why, requests. Exact numbers.

## Addendum (2026-12-08, 06:55): what lane t11 now waits on, in your files

Lane t11 finished writing its lane (commit 3f41814): `steering.rs` compiles whole
(`steering::steer_turn(runtime, SteerInputArg) -> Result<TurnSteerResult, RuntimeError>`), and
its turn files are written. Its request R-T11-4 (`lanes/t11/REQUESTS.md`) names what its
`execute_turn_command`, `run_control_only_turn_command` and the guide drain still wait on in
YOUR lane; take them in this order inside the brief's items:
- with item 1: `context::ensure_context_initialized` and `context_refresh::
  rebuild_context_prefix` (already there);
- right after item 1, before the tests: `read_session_todos_for_context` (the original's
  `methods/resume.ts`; your `resume.rs` has one function so far) and what `turn.rs` calls of
  `helpers/rewind.rs` and `helpers/agent_listing.rs` (both inherited files with screen code:
  add beside it);
- in item 3, these four skeletons FIRST, each written whole: `session_title` (419 lines of the
  original), `goal_summary_title` (296), `compact` (468), `plugin_reference` (150); then the
  rest, largest first.
After each: path and signature at the top of STATUS.md.
