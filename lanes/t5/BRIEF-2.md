# Lane t5, second brief (2026-12-02): the substrate under the runtime struct, then the struct

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (above all its last
section, "How to work": write in bulk, keep unchecked files wrapped, check each file),
`lanes/t5/BRIEF.md` (what one to one means; its rules bind you), `lanes/t5/STATUS.md` whole (the
map, the promise rule, the dependency order, the plan in ten parts, the blockers), then this
file. Bind the lane with `./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

- Commit 27f5161 is verified (3,349 tests passed, 0 failed, 2 ignored): the map, and of part 1
  the files `types.rs` (70 of 74 items), `command_queue.rs`, `deps.rs`, `model_selection.rs`.
- The coordinator's answers to your predecessor:
  - The promise rule is accepted as this lane's rule: one lock around `AgentRuntimeInternal`,
    every stretch between two awaits one critical section, every await with the lock released.
    It replaces the owner-thread wording of PORTING.md section 5 for the runtime.
  - R-T5-1 is answered by giving you the files: 17 more skeletons are yours now
    (`guard-manifest/lanes/t5.files`): `agent/` (index, loaded_skills, message_history,
    message_history_usage, runtime_input_presentation, session_history_hydrator,
    tool_part_order, tool_search_hydration, turn_machine, turn_state), `tool/scheduler.rs`,
    `hooks/types.rs`, `tool/executor/types.rs`, `tool/executor/errors.rs`,
    `tool/executor/events.rs` (3,349 TypeScript lines together).
  - The other skeletons of `tool/executor/` and `hooks/` are lane t7's (an agent starts on them
    when a slot is free); `runtime/helpers/` is lane t6's (an agent is porting them now). Files
    of those directories that already hold code stay with lanes t2 and t3.
  - R-T5-3 (an integration test file) comes with part 5.

## Work, in this order. Stop and report when the runtime struct can be constructed in a test,
## or earlier at a finished file when your context has grown large.

1. The substrate, one to one: the 17 files above, leaves first (turn_state, scheduler,
   hooks/types, executor types/errors/events, message_history and its usage file, then the
   rest of `agent/`).
2. The rest of part 1 of your plan: the four missing items of `types.rs`,
   `PromptRuntimeCommand.attachments`, the missing re-exports of `deps.rs`, then `internal.rs`,
   `execution_state.rs`, `session_mode_port.rs`, `permission_grant_recovery.rs`, `runtime.rs`,
   the three `internal_*_methods.rs` and `agent_runtime.rs` with its constructor. Where the
   constructor needs something of lane t7's executor files that does not exist yet, write
   everything else of the file and name the exact missing item in STATUS.md; no stand-in type.
3. A test that constructs the runtime over fake ports and checks the state the original's
   constructor leaves (pinned by a probe of the original).

Method (the user's order): write the files of a step in bulk, each unchecked file wrapped in
`#[cfg(any())] mod unverified { ... }` so that the crate keeps compiling for the other lanes;
then unwrap ONE file at a time, bring it to zero diagnostics, clippy, fmt and passing tests.

## Rules

Those of `lanes/t5/BRIEF.md`, unchanged: only your files and `lanes/t5/`; no new file, no new
dependency, no manifest change; no `todo!()` or placeholder in a done file; every expected value
pinned by the original; scratch only, no machine path in a test, nothing under the user's home;
no agent id in any file; no non-ASCII character in a Rust file; every build through `./x`; no
commit, no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no
terminal-UI crate, no change to build settings. Write `lanes/t5/STATUS.md` after every batch.

## Report format

Per file: done with its test count, written and still wrapped, or not written with the exact
missing item. Whether the runtime struct constructs. Every place where one to one could not be
kept and why, requests. Exact numbers.
