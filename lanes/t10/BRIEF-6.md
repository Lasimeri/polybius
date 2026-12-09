# Lane t10, sixth brief (2026-12-08): the last seven wrapped files, the model step among them

Read first, in this order: `lanes/t10/BRIEF.md` whole (its reading order and its rules bind
you unchanged), `lanes/t10/BRIEF-4.md` (the method of the unwrapping: it binds you),
`lanes/t10/STATUS.md` whole (five runs; the end-of-run block at the top, the signatures that
compile, the wrong guesses recorded per file: the header of `tools.rs` lists its own),
`lanes/t10/REQUESTS.md`, the tops of `lanes/t5/STATUS.md`, `lanes/t11/STATUS.md`,
`lanes/t7/STATUS.md`, `lanes/t8/STATUS.md` and `lanes/t6/STATUS.md` (re-read them before
every unwrap), then this file. Bind the lane with `./x claim t10`.

## State you start from

- Of 30 files (one is new, below), 20 are done, `turn_model_step_usage` is done except one
  item gated on lane t5's unwritten `record_model_usage_fact`, `tool_result_settlement` is
  partly unwrapped, and SEVEN are still wrapped and never compiled: `tools`,
  `streaming_recovery`, `streaming_tool_coordinator`, `turn_tools`, `model`, `sample_model`,
  `turn_model_step`. The lane has 20 tests (17 live).
- `repl/browser_turn_state.rs` (80 lines of the original, a one-line skeleton) is YOURS now:
  `settle_tool_results` waits on it, and so does lane t11's `browser_turn_screenshot`.
- Facts recorded by the last run, to save you the errors: `AgentRuntime` has `weak()` only (a
  strong handle is `runtime.weak().upgrade()`); `tool_calls` is `&[ToolCallInput]`; lane
  t11's `steering::steer_turn` takes `SteerInputArg`; a whole-file unwrap of `tools.rs` gave
  35 errors, so it goes in groups.
- Landed around you: `steering.rs` compiles whole (lane t11, commit 3f41814); the tool
  executor is complete; lane t5 is un-gating `ensure_context_initialized` and the context
  builder now.

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. `repl/browser_turn_state.rs`: whole, unwrapped, with a test pinned by a probe; its path
   and signatures at the top of STATUS.md (lane t11 reads them).
2. `tools.rs` in groups, `emit_file_mutation_checkpoint` first; then the rest of
   `tool_result_settlement.rs` (`settle_tool_results`).
3. `streaming_recovery`, `streaming_tool_coordinator`, `turn_tools`.
4. `model`, `sample_model`.
5. `turn_model_step` in groups, up to `run_model_backed_turn_step` (lane t11's `turn_loop`
   waits on it). The moment it compiles: path and signature at the top of STATUS.md.
6. Tests with every file, as BRIEF-4 says.

A callee of another lane that does not compile is never a reason to stop: gate the calling
function in place with `WAITS ON:`, write the request, take the next file. Before you call
something missing, open the file and look.

## Report format

As BRIEF-4. Say first how many of the 30 files are done, done except gated items, and still
wrapped, and whether `run_model_backed_turn_step` compiles.
