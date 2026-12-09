# Lane t7, third brief (2026-12-07): the tool registration, then the runners and the trait impl

Read first, in this order: `docs/PORTING.md`, `lanes/COMMON-RULES-T2-T3.md` (its last section,
"How to work", whole: bulk, wrapping, unwrap in groups), `lanes/RUNTIME-CYCLE-2026-12-07.md`
whole (the last section is the ruling on how a runtime method is called), `lanes/t7/BRIEF.md`
(what this lane is; its rules bind you), `lanes/t7/BRIEF-2.md` section "Ruling on your blocker"
(the model adapter newtype of `call_runner.rs`: it still binds you), `lanes/t7/STATUS.md`
(section 0, the file table, the exported signatures, the next steps), then this file. Bind the
lane with `./x claim t7` before the first edit; builds use `ZC_LANE=t7`.

## State you start from

- Commit 4b2cf70: `create_tool_executor(options: ToolExecutorOptions) -> Arc<ToolExecutorImpl>`
  compiles; `hook_flow.rs` (3 tests) and `permission_input_recheck.rs` (1 test) are done; the
  barrel `executor.rs` is unwrapped; 61 tests of `tool::executor::` passed. Gated in place in
  `impl_.rs`: `authorize_app_tool` (waits on `permission_flow.rs`), `execute` (waits on
  `call_runner.rs`), `execute_batch` and `execute_schedule` (wait on `batch_runner.rs`), and
  the `impl ToolExecutor for ToolExecutorImpl` block (waits on all of them).
- The runtime's constructor (lane t5) stores the executor as the interface: it needs
  `Arc<dyn ToolExecutor>`, so it waits on that `impl` block, hence on your four unwritten files
  (`permission_request.rs` 138 TypeScript lines, `permission_flow.rs` 338, `call_runner.rs` 821,
  `batch_runner.rs` 162).
- One file is new on this lane: `crates/zc-core/src/tool/handlers/index.rs` (a one-line
  skeleton; the original's `tool/handlers/index.ts`, 325 lines: the list `builtInTools` and
  `registerBuiltInTools(registry, options)` with its filters). Lane t6's
  `initialize_runtime_tooling` waits on `register_built_in_tools`; the constructor waits on
  that function. The handler files themselves are NOT yours (lanes t2 and t3): 25 functions
  of the form `pub fn <name>_tool_entry(..) -> ToolEntry` exist in `tool/handlers/*.rs` today,
  and 57 handler files are still skeletons.
- Running beside you: lane t5 (the runtime's methods) and lane t6 (`runtime/helpers/`).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `tool/handlers/index.rs`: `RegisterBuiltInToolsOptions`, the list of built-in entries in the
   ORIGINAL'S ORDER, and `register_built_in_tools(registry, options)` with every filter of the
   original (embedded search, allowed and disallowed names, the agent dispatch tools, Skill,
   SendMessage, and the rest of the function: read it whole). An entry whose handler file has
   no entry function yet is not left out silently: it stands in the list's source as a gated
   line (`#[cfg(any())]`) with `WAITS ON: <handler file>` at its place in the order, and
   STATUS.md lists the missing ones by name. Tests pinned by a probe of the original: for at
   least six option sets, the names the registry receives, in order, restricted to the entries
   the port has (the probe prints the full list; the test filters the expected list by the
   gated names, and says so). Write the exact path and signature at the top of STATUS.md.
2. `permission_request.rs`, then `permission_flow.rs`; un-gate `authorize_app_tool`.
3. `call_runner.rs` (with the model adapter newtype of the ruling); un-gate `execute`.
4. `batch_runner.rs`; un-gate `execute_batch` and `execute_schedule`, then the
   `impl ToolExecutor for ToolExecutorImpl` block. The moment it compiles, write at the top of
   STATUS.md that `create_tool_executor(..)` coerces to `Arc<dyn ToolExecutor>`.
   Write files 2 to 4 in bulk and wrapped first if that suits you, then unwrap one at a time,
   a large file in groups.

## Rules

Those of `lanes/t7/BRIEF.md`, unchanged: only your files (`guard-manifest/lanes/t7.files`) and
`lanes/t7/`; no new file, no new dependency, no manifest change; no `todo!()` or placeholder in
a done file; every expected value pinned by the original (`./x js <probe>`); scratch only, no
machine path in a test, nothing under the user's home; no agent id, session id or request id in
any file; no non-ASCII character in a Rust file; every build through `./x`; never dump a large
file or a long build log into your context; a wrapped file is formatted (`./x fmt-mine`); every
edit sequence is brace-balanced before a build; no commit, no push, no rack, no tunnel, no
outside network, no `/tmp`, no `rm`, no Python, no terminal-UI crate, no change to build
settings. Write `lanes/t7/STATUS.md` after every finished file. The crate compiles when you
stop.

## Report format

Per file: done with its test count, done except gated items (each with its `WAITS ON`), written
and still wrapped, or not written. Whether `register_built_in_tools` compiles (signature, how
many entries registered, which are gated). Whether `impl ToolExecutor for ToolExecutorImpl`
compiles. Every place where one to one could not be kept and why, requests. Exact numbers.
