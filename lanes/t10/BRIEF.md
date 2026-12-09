# Lane t10, first brief (2026-12-07): the model and the model step of a turn

Lane t10 is new. It was cut out of lane t5 (the runtime object) today, because lane t5 held 61
unwritten files with 13,908 lines of the original and one agent at a time could not carry them.
You port, one to one, the files of `apps/zcode-cli/packages/core/src/runtime/methods/` that
create the model, run one model step of a turn, and settle the tool parts of that step.

Read first, in this order: `docs/PORTING.md`; `lanes/COMMON-RULES-T2-T3.md`, its last section
"How to work" whole (write in bulk, keep unchecked files wrapped, unwrap in groups);
`lanes/RUNTIME-CYCLE-2026-12-07.md` whole (in-place gating; the ruling: a runtime method is
called as the callee file's free function with `runtime: &AgentRuntime` first, never through a
trait); `lanes/t5/BRIEF.md` (what one to one means: it binds you); of `lanes/t5/STATUS.md` the
top section (the free functions that compile today, with signatures), section 1 (the shape of
the runtime object), section 2 (THE PROMISE RULE: one lock around the state, every stretch
between two awaits one critical section, every await with the lock released; it binds every
line you write) and section 6; the trait files `crates/zc-core/src/runtime/internal_methods.rs`
and `internal_turn_methods.rs` only where you need a signature (grep the method name: each
free function has exactly the trait method's parameters and return type); then this file.
Bind the lane with `./x claim t10` before the first edit; builds use `ZC_LANE=t10`.

## Your files (27, `guard-manifest/lanes/t10.files`), all in `runtime/methods/`

Skeletons (one line each; TypeScript lines in brackets): `turn_model_step` (884), `model`
(520), `streaming_tool_coordinator` (426), `streaming_recovery` (370), `tools` (306),
`turn_tools` (298), `tool_result_settlement` (289), `turn_model` (218),
`turn_model_step_usage` (201), `model_status` (142), `sample_model` (125), `turn_tool_usage`
(82), `turn_tool_warnings` (82), `model_token_limits` (81), `tool_part_persistence` (81),
`model_runtime_headers` (72), `streaming_tool_synthetic_result` (71),
`turn_nested_model_usage` (60), `cancelled_stream_persistence` (54), `turn_step_finish` (46),
`tool_part_metadata` (40), `turn_tool_visibility` (34). Written by lane t5: `runtime_model.rs`
(13 gated items), `model_streaming_event_queue.rs` (its runtime-bound constructor gated),
`model_streaming_event.rs` (wrapped; its callee `append_event` compiles now),
`reasoning_stream.rs` and `model_request_session_type.rs` (done).

## What exists around you

- `&AgentRuntime` is a real type (`crate::runtime::agent_runtime::AgentRuntime`, `lock()`); it
  cannot be constructed yet (the constructor waits on the whole cycle), so a function over the
  runtime gets its test written NOW inside `#[cfg(any())]` beside the code with
  `WAITS ON: AgentRuntime::new`, its expected values pinned by a probe of the original today.
  A pure function gets a live test.
- Compiling callees: `append_event`, `create_event`, `persist_message`, `persist_part`, the
  configuration functions of `config::on_runtime` (lane t5); every helper of
  `runtime/helpers/` that the model step calls (`provider_request_messages`,
  `runtime_provider_request_messages`, `conversation`, `media_budget`, `turn_errors`,
  `streaming_tool_ledger`: lane t6, top of `lanes/t6/STATUS.md`); the tool executor is called
  through the trait `ToolExecutor` (its impl is lane t7's business, not a blocker for you).
- Beside you: lane t11 (the turn itself, the command queue, steering: it calls YOUR functions,
  so keep the top of your STATUS.md current) and lane t7 (the tool executor).

## Work, in this order. Stop and report at a finished file when your context has grown large.

1. FIRST, because lane t5's session persist functions wait on it: `turn_model.rs` as far as
   `persist_runtime_model_selection` (and what that needs: `model_token_limits`,
   `model_runtime_headers`, `model_status`, the gated rest of `runtime_model.rs`,
   `create_runtime_model`). The moment it compiles: its path and signature at the top of
   `lanes/t10/STATUS.md`.
2. Then the WHOLE remaining lane in bulk, every file wrapped in
   `#[cfg(any())] mod unverified { ... }`: `model`, `sample_model`, `turn_step_finish`,
   `turn_nested_model_usage`, `turn_model_step_usage`, `turn_model_step`, `tool_part_metadata`,
   `tool_part_persistence`, `cancelled_stream_persistence`, `streaming_tool_synthetic_result`,
   `streaming_recovery`, `streaming_tool_coordinator`, `tool_result_settlement`,
   `turn_tool_usage`, `turn_tool_warnings`, `turn_tool_visibility`, `tools`, `turn_tools`.
   Write as many as your context allows before you compile anything of them.
3. Unwrap one file at a time, callee first, a large file in groups: zero diagnostics, clippy,
   fmt, tests. A call into a file that does not compile yet (yours, lane t11's or lane t5's)
   gates the calling function in place with `WAITS ON: <path of the free function>`.
4. `model_streaming_event.rs` and the gated constructor of `model_streaming_event_queue.rs`.

Create `lanes/t10/STATUS.md` with the Write tool at your first finished file: at the top the
free functions that compile (path and signature, one line each), then one line per file
(done with its test count; done except gated items; written and still wrapped; not written),
then the places where one to one could not be kept. Requests go to `lanes/t10/REQUESTS.md`.

## Rules

Those of `lanes/t5/BRIEF.md`:
only your files (`guard-manifest/lanes/t10.files`) and `lanes/t10/`; no new file under
`crates/`, no new dependency, no manifest change; no `todo!()` or placeholder in a done file;
every expected value pinned by the original (`./x js <probe>`, run from `lanes/t10/scratch`,
probes live in `lanes/t10/`); scratch only, no machine path in a test, nothing under the
user's home; no agent id, session id or request id in any file; no non-ASCII character in a
Rust file; every build through `./x`; never dump a large file or a long build log into your
context; a wrapped file is formatted (`./x fmt-mine`); every edit sequence is brace-balanced
and re-read before a build (the Edit tool drops a trailing space of a replacement); no commit,
no push, no rack, no tunnel, no outside network, no `/tmp`, no `rm`, no Python, no terminal-UI
crate, no change to build settings. The crate compiles when you stop.

## Report format

Per file its state as in STATUS.md. Whether `persist_runtime_model_selection` and
`create_runtime_model` compile. Every place where one to one could not be kept and why,
requests. Exact numbers, and the counts of your last `./x test -p zc-core --lib runtime::` run.
