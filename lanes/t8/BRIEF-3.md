# Lane t8, third brief (2026-12-07): the next items the runtime lanes wait on

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (with its last
section, "How to work"), `lanes/RUNTIME-CYCLE-2026-12-07.md`, `lanes/t8/BRIEF.md` (its rules
bind you), `lanes/t8/STATUS.md` whole, `lanes/t8/REQUESTS.md`, the entry R-T6-2 of
`lanes/t6/REQUESTS.md`, the top of `lanes/t6/STATUS.md` and of `lanes/t5/STATUS.md`, then this
file. Bind the lane with `./x claim t8` before the first edit; builds use `ZC_LANE=t8`.

## State you start from

- Commit 6448d47 is verified. Lane t8 has 18 files done, 4 with gated items, 1 skeleton
  (`tool/search/exposure.rs`). The field sweep (R-T8-1) is done and committed (50a01f1):
  `ToolMetadata.mcp_presentation` and all the other fields exist.
- Your requests R-T8-5, R-T8-7 and R-T8-8 are answered by giving you the files: nine more
  skeletons are yours now (32 files in `guard-manifest/lanes/t8.files`):
  `memory/extraction.rs`, `memory/dream.rs`, `memory/memory_agent_loop.rs`,
  `memory/directory.rs`, `memory/origin_session.rs`, `model/auxiliary_model_options.rs`,
  `subagent/persistent_memory_prompt.rs`, `tool/search/local_projection.rs`,
  `tool/search/description.rs`.

## Work, in this order. Stop and report when all are done, or at a finished file when your
## context has grown large.

1. `memory/extraction.rs` FIRST: the runtime's state struct (lane t5, `runtime/internal.rs`)
   waits on `MemoryExtractionScheduler<..>` through lane t6's
   `ProjectMemoryExtractionScheduler` (R-T6-2 names the shapes lane t6 coded against: keep
   them). What takes the runtime or a file of another lane that does not exist yet stays
   gated IN PLACE inside `#[cfg(any())]` with a `WAITS ON:` note; the types compile.
2. `model/auxiliary_model_options.rs`, then un-gate `run_memory_selector` and its helpers in
   `memory/recall/selector.rs` and the re-export in `memory/recall/index.rs`.
3. `memory/directory.rs`, `subagent/persistent_memory_prompt.rs`, then un-gate
   `load_persistent_agent_memory` in `subagent/persistent_memory.rs`.
4. `tool/search/description.rs`, `tool/search/local_projection.rs`, then un-gate
   `project_tool_references` in `tool/search/history.rs`, then `tool/search/exposure.rs`.
5. `memory/dream.rs`, `memory/memory_agent_loop.rs`, `memory/origin_session.rs` (lane t6's
   dream and recall helpers wait on them).
6. What is missing of zc-contracts `hooks/workspace_hook_trust.rs`.

## Rules and report format

Those of `lanes/t8/BRIEF.md`, unchanged: one to one; write in bulk, unchecked files wrapped,
one file unwrapped and checked at a time; never rename or change the signature of an existing
item; only your files; every build through `./x` (only what you need); no commit, no push, no
rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no
change to build settings. Write every new public signature into `lanes/t8/STATUS.md`.
