# Lane t8, fourth brief (2026-12-08): four blockers first, then the lane's skeletons

Lane t8 holds the files that other lanes of the runtime port wait on. Read first, in this
order: `docs/PORTING.md`; `lanes/COMMON-RULES-T2-T3.md`, its last section "How to work" whole
(write in bulk, keep unchecked files wrapped, unwrap in groups); `lanes/RUNTIME-CYCLE-2026-12-
07.md` whole (in-place gating; a runtime method is called as the callee file's free function
with the runtime as first argument); `lanes/t8/BRIEF.md` (what this lane is; its rules bind
you); `lanes/t8/STATUS.md` (the TOP block, the file table, section 0b); the requests addressed
to you: R-T5-19 and R-T5-20 in `lanes/t5/REQUESTS.md`, R-T6-4 in `lanes/t6/REQUESTS.md` (they
give the exact signatures the callers are written against); then this file. Bind the lane with
`./x claim t8` before the first edit; builds use `ZC_LANE=t8`.

## State you start from

- The lane's last run (commit c437069, 2026-12-07) delivered `memory/extraction.rs`. Since
  then 18 more one-line skeletons were moved to this lane (50 files in
  `guard-manifest/lanes/t8.files`): they sat in idle lanes and blocked the runtime lanes.
- Compiled code of three lanes is gated on four small files of yours:
  1. `tool/search/exposure.rs` (220 lines in the original): `resolve_tool_search_mode`
     (lane t5's `get_tools`, and through it `persist_user_prompt` and the command queue's
     drain) and `build_tool_exposure` (lane t6's `prepare_runtime_provider_request`);
  2. `runtime_task/workflow_notification_copy.rs` (372): `format_workflow_blocked_notification`
     (lane t5's `create_workflow_blocked_reminder`, which the runtime's constructor calls);
  3. `memory/directory.rs` (26): `ensure_memory_directory_exists` (lane t5's context files);
  4. the small neighbours of 1: `tool/search/description.rs` (30), `local_projection.rs` (31),
     `search.rs` (107).
- Running beside you: lane t7 (the tool executor's call runner) and lane t10 (unwrapping the
  model step). Lane t5 has no agent at this moment; it un-gates from the top of your STATUS.md.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The four blockers, in the order above, each file whole, unwrapped, zero diagnostics,
   clippy, fmt, tests pinned by a probe of the original. After EACH: the exact path and
   signature of what compiles at the top of `lanes/t8/STATUS.md`, and one line saying which
   request it answers. Where a caller's expected signature (in the request) and the original
   disagree, follow the original and say so in that line.
2. Then the rest of the lane's skeletons in bulk, each written whole and wrapped, small files
   first: `runtime_task/index.rs`, `context/index.rs`, `environment.rs`, `output.rs`,
   `memory/origin_session.rs`, `subagent/index.rs`, `subagent/runtime_task_registry.rs`,
   `subagent/completion_notification.rs`, `subagent/borrowed_mcp_port.rs`,
   `subagent/mcp_config.rs`, `subagent/computer_use_policy.rs`,
   `subagent/persistent_memory_prompt.rs`, `subagent/tool_event_mirror.rs`,
   `session_context/parts.rs`, `session_context/topic_archive.rs`,
   `session_context/topic_resource.rs`, `memory/dream.rs`, `memory/memory_agent_loop.rs`,
   `compact/microcompact.rs`, the top-level barrel `index.rs` last, and of zc-contracts
   `hooks/workspace_hook_trust.rs` if your STATUS still lists it as not written.
3. Unwrap them one at a time, leaves first; un-gate what your earlier runs left gated on them
   (`load_persistent_agent_memory`, `project_tool_references`).

A file of this lane that holds working code of the screen (check before you edit: more than a
`//!` line) keeps that code, its public signatures and its tests exactly as they are; you add
beside it. A callee of another lane that does not compile is never a reason to stop: gate the
calling function in place with `WAITS ON:`, write the request into `lanes/t8/REQUESTS.md`, take
the next file. Before you call something missing, open the file and look.

## Rules

Those of `lanes/t8/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t8.files`) and
`lanes/t8/`; no new file under `crates/`, no new dependency, no manifest change; no `todo!()`
or placeholder in a done file; every expected value pinned by the original (`./x js <probe>`);
scratch only, no machine path in a test, nothing under the user's home; no agent id, session id
or request id in any file; no non-ASCII character in a Rust file; every build through `./x`;
never dump a large file or a long build log into your context; a wrapped file is formatted
(`./x fmt-mine`); every edit sequence is brace-balanced and re-read before a build; in a test
never rely on thread start order; no commit, no push, no rack, no tunnel, no outside network,
no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings. The crate
compiles when you stop.

## Report format

Per file: done with its test count, done except gated items (each with its `WAITS ON`), written
and still wrapped, or not written. Which of the four blockers compile, with path and signature.
Every place where one to one could not be kept and why, requests. Exact numbers.

## Addendum (2026-12-08, 06:45): your step 1 landed; step 2 has a new order, and one correction

Commit e41fb90 holds your four blockers, verified. Two things changed for the rest:

1. FIVE of the skeletons of step 2 now block a whole lane. Lane t12 wrote the subagent runner
   (2,162 lines of the original) and the runtime's subagent methods; almost none of it can be
   unwrapped until these exist (its requests R-T12-1 and R-T12-2 in `lanes/t12/REQUESTS.md`
   give the exact shapes it is written against): `subagent/completion_notification.rs` FIRST
   (all three background finalizers of the runner call it; the screen's version in
   `crates/polybius/src/` can be read as a reference of behaviour, the original is the
   source), then `subagent/borrowed_mcp_port.rs`, `subagent/computer_use_policy.rs`,
   `subagent/mcp_config.rs`, `subagent/tool_event_mirror.rs`. Write and check these five one
   by one, each whole and unwrapped with tests, before the bulk step; their paths and
   signatures at the top of STATUS.md after each. Then `subagent/persistent_memory_prompt.rs`
   (un-gates your own `load_persistent_agent_memory`), then the rest of step 2 as written.
2. A correction to a premise of your last run: `zc_regex` IS a dependency of the core crate
   (`crates/zc-core/Cargo.toml`; 25 files use it; contract in `docs/FOUNDATIONS.md`). In
   `tool/search/exposure.rs` you wrote the word-boundary test and the `mcp__` name split by
   hand "without a regex engine". Where the original uses a regular expression there, port
   the pattern through `zc_regex` and keep the tests; keep a hand-written matcher only where
   FOUNDATIONS documents the pattern's feature as unsupported, and say so in the file. The
   hand-written `locale_compare` stays (no collation library is allowed); say in its doc
   comment exactly which inputs it was pinned on.
