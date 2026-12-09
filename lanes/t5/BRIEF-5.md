# Lane t5, fifth brief (2026-12-07): what the runtime tooling calls, then the session persist

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole), `lanes/RUNTIME-CYCLE-2026-12-07.md` whole (the ruling: a runtime method
is called as the callee file's free function), `lanes/t5/BRIEF.md` (what one to one means; its
rules bind you), `lanes/t5/BRIEF-4.md` section "State you start from" (THE RULE FOR THESE 19
FILES: it still binds you), `lanes/t5/STATUS.md` (the top section with the list of compiling
free functions and the traps, the file table, section 7 with the seventh run), then this file.
Bind the lane with `./x claim t5` before the first edit; builds use `ZC_LANE=t5`.

## State you start from

- Commit 7d74d21: `append_event` compiles with its aggregate log, the durable persist and both
  process-wide maps; `record_tool_usage_from_event`; the two checkpoint writers and two restore
  functions over the runtime; 14 configuration functions in `config::on_runtime`;
  `timeline_persistence.rs` whole; `ThrownError.turn_fault`; the field
  `memory_extraction_scheduler` un-gated. 232 tests of `runtime::` and `agent::` passed.
- Gated: `ensure_session_persisted` and `persist_session` (`WAITS ON: methods/turn_model.rs
  persist_runtime_model_selection`), hence the four persist functions of
  `message_persistence.rs`. Still wrapped: `context.rs`, `context_refresh.rs`, `residency.rs`,
  `dynamic_workflow_blocked_reminder.rs`, `model_streaming_event.rs`. Not written: the model
  files, the tests over a constructed runtime.
- The constructor waits on two things only: `impl ToolExecutor for ToolExecutorImpl` (lane t7
  is writing the four runner files it needs, and `register_built_in_tools`) and lane t6's
  `initialize_runtime_tooling`, which itself waits on SEVEN functions of yours (item 1).
- R-T5-17 (the usage store behind the session store) is granted: the coordinator adds the
  default method `as_usage_store` to `SessionStorePort` in zc-contracts; watch for the
  coordinator's message, then change your one line of `usage_store_for` and pin a test.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. The seven functions `initialize_runtime_tooling` calls, each in the file where the original
   has it, as a free function over the runtime with the trait method's parameters:
   `resolve_runtime_embedded_search_enabled`, `is_stale_branch_runtime_task_event`,
   `steering::steer_turn`, `background_notifications::enqueue_background_task_notification`,
   `background::stop_background_task` (un-gate), `create_runtime_session_mode_port` (unwrap
   `session_mode_port.rs`), `deps::get_current_trace_context`. Where one of them calls
   something that does not compile yet, gate that inner call's function in place and say
   exactly what it waits on; a function that compiles with one branch gated is not possible in
   Rust, so port its callee first when the callee is yours. After each: its path and signature
   at the top of STATUS.md (lane t6 un-gates the tooling from that list).
2. `AgentRuntime::new`: rewrite its executor call to the real names
   (`crate::tool::executor::{create_tool_executor, ToolExecutorOptions}`), so that only the two
   `WAITS ON` notes of the state above remain. It stays gated.
3. `persist_runtime_model_selection` of `methods/turn_model.rs` (and what it needs of that
   file); then un-gate `ensure_session_persisted`, `persist_session` and the four persist
   functions of `message_persistence.rs`.
4. The tests owed since BRIEF-3: for every function over the runtime that compiles, the test
   written now inside `#[cfg(any())]` beside the code with `WAITS ON: AgentRuntime::new`, its
   expected values pinned by a probe of the original today. One probe file for the whole batch
   is fine. Seven runs produced 232 tests for 3,500 lines of runtime methods: the tests are
   the debt of this lane.
5. The rest of the configuration functions over the runtime (`get_tools`, `update_config`,
   `get_context_builder`, `notify_external_child_session_event`, `create_child_client_ports`,
   `get_pending_permission_requests`, `set_execution_state`, `get_session_shell_selection`),
   `record_model_usage_fact` and `record_turn_usage_fact`.
6. The wrapped files: `model_streaming_event.rs` (its callee `append_event` compiles now),
   `context.rs`, `context_refresh.rs`, `residency.rs`, `dynamic_workflow_blocked_reminder.rs`.
7. The model files in bulk and wrapped, then unwrapped in groups (BRIEF-3, part 2).
8. When the top of `lanes/t7/STATUS.md` says the executor coerces to `Arc<dyn ToolExecutor>`
   and the top of `lanes/t6/STATUS.md` says `initialize_runtime_tooling` compiles: un-gate
   `AgentRuntime::new`, `impl Drop`, `close_browser_session`; the construction test; then the
   tests of item 4.

## Rules

Those of `lanes/t5/BRIEF.md` and of BRIEF-4, unchanged: only your files and `lanes/t5/`; no new
file, no new dependency, no manifest change; no `todo!()` or placeholder in a done file; every
expected value pinned by the original (`./x js <probe>`); scratch only, no machine path in a
test, nothing under the user's home; no agent id, session id or request id in any file; no
non-ASCII character in a Rust file; every build through `./x`; never dump a large file or a
long build log into your context; a wrapped file is formatted (`./x fmt-mine`); every edit
sequence is brace-balanced and re-read before a build (the Edit tool drops a trailing space of
a replacement: `use crate::` became `usecrate::` twice); the screen still builds after every
inherited file (`./x mine -p polybius`); no commit, no push, no rack, no tunnel, no outside
network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings.
The crate compiles when you stop.

## Report format

Per file: done with its test count, compiles with its test waiting on the constructor, done
except gated items (each with its `WAITS ON`), written and still wrapped, or not written.
Which of the seven functions of item 1 compile. Whether the runtime constructs. Every place
where one to one could not be kept and why, requests. Exact numbers.
