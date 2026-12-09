# Lane t6, second brief (2026-12-07): the scheduler type, the runtime tooling, the skeletons

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole: bulk, wrapping, unwrap in groups), `lanes/RUNTIME-CYCLE-2026-12-07.md`
whole (the last section is the ruling on how a runtime method is called: the callee file's
free function with the runtime as first argument, never a trait call), `lanes/t6/BRIEF.md`
(what this lane is; its rules bind you), `lanes/t6/STATUS.md` (the top section, the run 3
table, the file table), the TOP block and section 0b of `lanes/t8/STATUS.md`, the top section
of `lanes/t5/STATUS.md`, then this file. Bind the lane with `./x claim t6` before the first
edit; builds use `ZC_LANE=t6`.

## State you start from

- Commit 6448d47 (your predecessor's run 3): the types of the project memory helpers compile
  and are exported; the functions that take the runtime are written and gated in place (about
  900 lines that never compiled).
- Commit c437069 (lane t8): `crate::memory::extraction::MemoryExtractionScheduler<T>` compiles
  (9 tests). It answers your lane's request R-T6-2. Lane t8 asks three things of you:
  `ProjectMemoryExtractionSnapshot` fills the three path fields (`memory_root`,
  `working_directory`, `workspace_root`) from its `ProjectMemoryAgentContext`; it implements
  `MemoryExtractionSnapshotSource`; the execute closure receives
  `MemoryExtractionExecutionInput<T>`. `run_memory_selector` (R-T8-5) compiles too.
- Commit 5a69ddc (lane t5): `&AgentRuntime` is a real type
  (`crate::runtime::agent_runtime::AgentRuntime`, `lock()`), but it implements no method trait
  until the very end: hence the ruling.
- Running beside you: lane t5 (unwrapping `runtime/methods/*.rs`; the free functions that
  compile are listed at the top of `lanes/t5/STATUS.md` and the list grows during your run) and
  lane t7 (the tool executor; `create_tool_executor` does not exist yet, watch the top of
  `lanes/t7/STATUS.md`).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `project_memory_extraction.rs`: the snapshot type with lane t8's three points and the alias
   `ProjectMemoryExtractionScheduler` compile and are exported; the functions that take the
   runtime stay gated in place. The moment the alias compiles, write its exact path at the top
   of `lanes/t6/STATUS.md`: lane t5's field `memory_extraction_scheduler` waits on it.
2. `runtime_tools.rs`: `initialize_runtime_tooling` is the second item the runtime's
   constructor waits on. Rewrite its calls of runtime methods to free-function calls (the
   ruling), un-gate everything whose callees compile, and leave the rest gated in place with
   exact `WAITS ON: <path>` notes. Write at the top of STATUS.md what still stands between it
   and compiling, item by item.
3. The skeletons, leaves first, written in bulk and wrapped, then unwrapped one at a time:
   `turn_errors`, `streaming_tool_ledger`, `conversation`, `media_budget`,
   `media_observability`, `provider_entry_origins`, `provider_mid_conversation_system`,
   `provider_request_messages`, `runtime_provider_request_messages`; then `gen_ui_output` and
   `permission_grant_resume` (still wrapped), then the re-exports of `index.rs`. The turn loop
   of lane t5 calls most of these.
4. The gated functions of the project memory helpers (`project_memory_recall`, `_dream`,
   `_agent`, `_extraction`): rewrite to free-function calls and un-gate as their callees
   compile.

## Rules

Those of `lanes/t6/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t6.files`) and
`lanes/t6/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>`, run from
`lanes/t6/scratch`); scratch only, no machine path in a test, nothing under the user's home; no
agent id, session id or request id in any file; no non-ASCII character in a Rust file; every
build through `./x`; never dump a large file or a long build log into your context; no commit,
no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
crate, no change to build settings. Write `lanes/t6/STATUS.md` after every finished file. The
crate compiles when you stop.

## Report format

Per file: done with its test count, done except gated items (each with its `WAITS ON`), written
and still wrapped, or not written. Whether `ProjectMemoryExtractionScheduler` and
`initialize_runtime_tooling` compile, with their paths and signatures. Every place where one to
one could not be kept and why, requests. Exact numbers.
