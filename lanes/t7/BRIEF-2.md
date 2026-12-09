# Lane t7, second brief (2026-12-07): `create_tool_executor` first, then the runners

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole: bulk, wrapping, unwrap in groups), `lanes/RUNTIME-CYCLE-2026-12-07.md`
whole (the last section is the ruling on how a runtime method is called), `lanes/t7/BRIEF.md`
(what this lane is; its rules bind you), `lanes/t7/STATUS.md` (file table, section 3 "Next
steps", the exported signatures), then this file. Bind the lane with `./x claim t7` before the
first edit; builds use `ZC_LANE=t7`.

## State you start from

- Commit bdccfd2: of `tool/executor/`, `validation.rs`, `approval_gate.rs`,
  `permission_input_adjustments.rs`, `memory_file_permission.rs`, `model_status_sink.rs` are
  done (85 lane tests). `permission_input_recheck.rs` is written, wrapped and was never
  compiled. Not written: `hook_flow.rs`, `permission_request.rs`, `permission_flow.rs`,
  `call_runner.rs`, `batch_runner.rs`, `impl_.rs`. `executor.rs` (the barrel) is written and
  wrapped.
- The runtime's constructor (`AgentRuntime::new`, lane t5) waits on exactly one item of this
  lane: `create_tool_executor` of `impl_.rs`. Lane t6's `initialize_runtime_tooling` waits on
  it too. It is the most awaited function of the whole port at this moment.
- Running beside you: lane t5 (unwrapping `runtime/methods/*.rs`; the free functions that
  compile are listed at the top of `lanes/t5/STATUS.md`) and lane t6 (`runtime/helpers/`).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. Unwrap `permission_input_recheck.rs` (zero diagnostics, clippy, fmt, its test pinned by a
   probe).
2. `impl_.rs` EARLY, in the manner of the cycle protocol: the executor type, its state and
   `create_tool_executor` compile; every method whose callee (a runner or a flow file) is not
   written yet stays gated IN PLACE with `WAITS ON: <path>`. The moment `create_tool_executor`
   compiles, write its exact path and signature at the top of `lanes/t7/STATUS.md` (lanes t5
   and t6 read it there), then un-wrap the barrel `executor.rs` as far as it compiles.
   A test: construct the executor over the shared test deps and check what the original's
   `createToolExecutor` leaves (pinned by a probe).
3. The flows and runners in dependency order, written in bulk and wrapped, then unwrapped one
   at a time: `hook_flow`, `permission_request`, `permission_flow`, `call_runner`,
   `batch_runner`; after each, un-gate the methods of `impl_.rs` that waited on it.

## Ruling on your blocker (`context.model`)

The original hands the session's `Model` itself to the tool (`context.model`); the port's
`ToolExecutionContext.model` is the narrowed port `Arc<dyn ToolModelPort>` (two methods), and
your deps hold an `Arc<dyn Model>`. Write the adapter yourself, in your own file
(`call_runner.rs` or `model_status_sink.rs`): a private newtype around the `Arc<dyn Model>`
(already wrapped by the status sink) that implements `ToolModelPort` the way the trait's text
describes it (`optionSpecs.maxOutputTokens.max`; `generateText` without tools through
`model/auxiliary_model_options.rs`, which is done since commit c437069). Three implementors
exist to read the mapping from: `crates/polybius/src/chat_agent.rs` (`EndpointModel`) and the
test modules of `tool/handlers/webfetch.rs` and `webfetch_processing.rs`. List it in your
report as a place where one to one could not be kept (the original relies on structural
typing). Do not change `tool/types.rs` (lane t8's file).

## Rules

Those of `lanes/t7/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t7.files`) and
`lanes/t7/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>`); scratch only, no
machine path in a test, nothing under the user's home; no agent id, session id or request id in
any file; no non-ASCII character in a Rust file; every build through `./x`; never dump a large
file or a long build log into your context; no commit, no push, no rack, no tunnel, no outside
network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build settings.
Write `lanes/t7/STATUS.md` after every finished file. The crate compiles when you stop.

## Report format

Per file: done with its test count, written and still wrapped, or not written with the exact
missing item. Whether `create_tool_executor` compiles, with its signature. Every place where
one to one could not be kept and why, requests. Exact numbers.
