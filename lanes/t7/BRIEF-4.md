# Lane t7, fourth brief (2026-12-07): the permission flow, the runners, the trait impl

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole, `lanes/t7/BRIEF.md` (what
this lane is; its rules bind you), `lanes/t7/BRIEF-2.md` section "Ruling on your blocker" (the
model adapter newtype of `call_runner.rs`: it still binds you), `lanes/t7/STATUS.md` (section
00 with the exported signatures, the file table, section 3), `lanes/t7/REQUESTS.md`, then this
file. Bind the lane with `./x claim t7` before the first edit; builds use `ZC_LANE=t7`.

## State you start from

- Commit ee30385: `register_built_in_tools` compiles (21 of 44 entries; 23 gated on handler
  files of other lanes, request R-T7-7); `permission_request.rs` done (4 tests);
  `permission_flow.rs` written and wrapped; `call_runner.rs` (821 TypeScript lines) and
  `batch_runner.rs` (162) not written. Gated in `impl_.rs`: `authorize_app_tool`, `execute`,
  `execute_batch`, `execute_schedule` and the `impl ToolExecutor for ToolExecutorImpl` block.
  218 tests of `tool::` passed.
- The coordinator's answer to R-T7-8, R-T7-9 and R-T7-5 is ownership. The 12 files of
  `tool/executor/` that the screen's lanes held are YOURS now (55 files in your list):
  `permission_response.rs`, `permission_capability.rs`, `permission_input.rs`,
  `permission_rules.rs`, `permission_suggestions.rs`, `result_content_projection.rs`,
  `result_display.rs`, `result_serialization.rs`, `turn_control.rs`,
  `background_task_output.rs`, `background_task_registry.rs`, `background_tasks.rs`.
- THE RULE FOR THESE 12 FILES: they hold working code with tests, and the installed program's
  screen (`crates/polybius/src/chat*.rs`) calls it every day; `chat_approval.rs` matches on
  `PermissionFlowResult::Denied(error)` as it is today. That code, its public signatures and
  its tests stay exactly as they are. You ADD the original's shapes beside them, in an inner
  module of the same file (lane t5 named its module `on_runtime` in `methods/config.rs`; name
  yours `on_executor`): the flow result whose denied case carries a `ToolExecutionResult`
  (`{ allowed: false; result }` of permission-response.ts), `interpret_permission_response`
  over `&PermissionResponderRaceOutcome` with the denial results built by
  `create_error_result` / `create_permission_error_result` as the original builds them, and
  `resolve_runtime_permission_context` in `permission_capability.rs`. Where the logic is the
  same, the new function reaches the existing core, never a second copy. After each of these
  files: `./x mine -p polybius` shows 0 errors and the file's own tests pass.
- Running beside you: lane t10 (the model step of a turn) and lane t11 (the turn, the command
  queue, steering): both call the executor through the trait `ToolExecutor`.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `permission_response.rs` and `permission_capability.rs`: the additions above, with tests
   pinned by a probe. Then unwrap `permission_flow.rs` onto them; un-gate
   `authorize_app_tool`.
2. `call_runner.rs` (with the model adapter newtype of the ruling); un-gate `execute`.
3. `batch_runner.rs`; un-gate `execute_batch` and `execute_schedule`, then the
   `impl ToolExecutor for ToolExecutorImpl` block. The moment it compiles, write at the top of
   STATUS.md that `create_tool_executor(..)` coerces to `Arc<dyn ToolExecutor>`: lane t6's
   `initialize_runtime_tooling` waits on that line.
4. R-T7-5, if the run still has room: a background-task waiter reachable from the executor's
   deps in `background_tasks.rs` (yours now), so that tracking settles at once as in the
   original; pinned by a test that proves no one-second poll remains on that path.

## Rules

Those of `lanes/t7/BRIEF.md`:
only your files (`guard-manifest/lanes/t7.files`) and `lanes/t7/`; no new file under
`crates/`, no new dependency, no manifest change; no `todo!()` or placeholder in a done file;
every expected value pinned by the original (`./x js <probe>`, run from `lanes/t7/scratch`,
probes live in `lanes/t7/`); scratch only, no machine path in a test, nothing under the
user's home; no agent id, session id or request id in any file; no non-ASCII character in a
Rust file; every build through `./x`; never dump a large file or a long build log into your
context; a wrapped file is formatted (`./x fmt-mine`); every edit sequence is brace-balanced
and re-read before a build (the Edit tool drops a trailing space of a replacement); no commit,
no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
crate, no change to build settings. The crate compiles when you stop.

## Report format

Per file: done with its test count, done except gated items (each with its `WAITS ON`), written
and still wrapped, or not written. Whether `impl ToolExecutor for ToolExecutorImpl` compiles.
Every place where one to one could not be kept and why, requests. Exact numbers.
