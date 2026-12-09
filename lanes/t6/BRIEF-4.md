# Lane t6, fourth brief (2026-12-08): un-gating against what landed

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole, `lanes/t6/BRIEF.md` (what
this lane is; its rules bind you), `lanes/t6/STATUS.md` (the top, the run 5 section, the file
table), `lanes/t6/REQUESTS.md`, then the tops of `lanes/t5/STATUS.md`, `lanes/t7/STATUS.md`,
`lanes/t8/STATUS.md`, `lanes/t10/STATUS.md` and `lanes/t11/STATUS.md` (the functions that
compile there TODAY, with signatures: this run is written from those lists), then this file.
Bind the lane with `./x claim t6` before the first edit; builds use `ZC_LANE=t6`.

## State you start from

- Your lane's last run (commit dccd6b0) finished the helpers of the turn loop; 135 tests of
  `runtime::helpers::`. Since then the coordinator made `turn_errors::error_record`
  `pub(crate)` (lane t10 reads it) and `ThrownError` gained
  `context: Option<Box<Map<String, Value>>>` (commit 1147d67; your three literals name it).
- Gated in your files, on things that have landed since:
  - `runtime_provider_request_messages::prepare_runtime_provider_request` waited on lane t8's
    `build_tool_exposure`: it compiles (`crate::tool::search::exposure`). It returns a
    `Result`; `loaded_tool_call_ids` is a `HashSet<String>`; the mode to compare with is
    `ResolvedToolSearchMode::Native` of zc-contracts, with `as_str()` from the trait
    `ResolvedToolSearchModeName`.
  - `runtime_tools::initialize_runtime_tooling` waited on the tool executor: it is complete
    (`crate::tool::executor::{create_tool_executor, ToolExecutorOptions}` gives an
    `Arc<dyn ToolExecutor>`, commit f06c2ca) and `register_built_in_tools` compiles at
    `crate::tool::handlers::index` (its flags are `Option<bool>`; your code imports it from
    the wrong module, lane t7's request R-T7-6). Of its callees in lane t5, `append_event`,
    `stop_background_task`, `create_runtime_session_mode_port`, `set_working_directory`,
    `get_current_trace_context`, `is_stale_branch_runtime_task_event` and
    `resolve_runtime_embedded_search_enabled` compile or are being un-gated now; lane t11's
    `steer_turn` and `enqueue_runtime_command` do not compile yet.
- Running beside you: lanes t5 (un-gating, then tests), t11 (the turn, steering), t12 (the
  subagent runner).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `turn_errors::error_record`: the JSON record of a thrown value carries `context` when the
   error has one, as the original reads `error.context` by property access; pinned by a probe
   (an error with a context, one without, a `CoreError` with its own context).
2. `prepare_runtime_provider_request`: un-gate against the real `build_tool_exposure`; its
   test pinned by a probe.
3. `initialize_runtime_tooling`: correct every import and call against the real signatures
   (grep the files, do not trust the old notes); un-gate every helper whose callees compile;
   what still waits is gated in place with the exact remaining `WAITS ON` (expected: lane
   t11's `steer_turn` and `enqueue_runtime_command`). The top of STATUS.md lists, item by
   item, what still stands between this function and compiling.
4. The gated functions of the project memory helpers (`project_memory_recall`, `_dream`,
   `_agent`, `_extraction`): the same treatment.
5. Tests for `gen_ui_output` and `permission_grant_resume`, written inside `#[cfg(any())]`
   with `WAITS ON: AgentRuntime::new`, values pinned by a probe today.

A callee of another lane that does not compile is never a reason to stop: gate the calling
function in place, write the request, take the next item. Before you call something missing,
open the file and look.

## Rules

Those of `lanes/t6/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t6.files`) and
`lanes/t6/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>` from
`lanes/t6/scratch`); scratch only, no machine path in a test, nothing under the user's home; no
agent id, session id or request id in any file; no non-ASCII character in a Rust file; every
build through `./x`; never dump a large file or a long build log into your context; every file
you leave is formatted (`./x fmt-mine`); every edit sequence is brace-balanced and re-read
before a build; where code settles a race on threads the loser is cancelled before the result
becomes visible, and a test never relies on thread start order; no commit, no push, no rack,
no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change
to build settings. The crate compiles when you stop.

## Report format

Per file: done with its test count, done except gated items (each with its exact `WAITS ON`),
or unchanged. What still stands between `initialize_runtime_tooling` and compiling, item by
item. Every place where one to one could not be kept and why, requests. Exact numbers.
