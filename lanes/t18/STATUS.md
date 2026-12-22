# Lane t18 STATUS (run 1, 2026-12-21): `polybius chat` on the ported runtime, behind a switch

## Result

The switch exists (`--runtime` of `polybius chat`, or `POLYBIUS_RUNTIME=1`; off by default; one
help line calls it EXPERIMENTAL). With it on, a prompt turn runs through `create_agent_runtime`
and the input facade's `submit_prompt`; its session events reach the screen as
`NetEvent::Session` and are folded by the original's reducer; the approval panel answers the
runtime's permission requests; Escape cancels the turn's token. With it off nothing of this is
built and the screen's own loop runs unchanged.

Existing polybius tests: before the first edit 152 unit + 173 integration (106 + 38 + 20 + 3 +
3 + 3), 0 failed; at the end see the last run in the report (equal counts required).

## The proof: crates/polybius/tests/runtime_loop.rs (4 tests, all pass)

Each scenario runs the same scripted bodies from a `TcpListener` on 127.0.0.1 port 0 twice: path
(A) `chat_agent::run_turn` with real HTTP (`fetch: None`), path (B) `chat_runtime`. Scratch
project and HOME under `CARGO_TARGET_TMPDIR`; the test asserts no request names the real HOME.
Note: `tests/agent_loop.rs` does not use a loopback server (it uses `zc_aisdk::fetch::CannedFetch`);
this test has its own minimal server (content-length and chunked request bodies).

| scenario | A end | B end | requests A / B | first body sizes A / B (bytes) | transcript rows |
|---|---|---|---|---|---|
| (a) plain answer | Complete | Complete | 1 / 1 | 37,414 / 67,187 | equal |
| (b) one Read, then the answer | Complete | Complete | 2 / 2 | 37,426 + 37,733 / 67,197 + 67,504 | equal (prompt, `Read notes.txt`, answer) |
| (c) Escape while answering | Stopped | Stopped | 1 / 1 | 37,417 / 67,192 | equal (incl. `interrupted`) |
| (d) Write asks, granted (up up return) | Complete | Complete | 2 / 2 | 37,419 + 37,931 / 67,198 + 67,710 | equal; panel status both `Permission approved for Write.` |

First difference of every first request body: char 34. A sends first a user message with the
agent listing reminder (`<system-reminder>\nAvailable agent types ...`); B sends the original's
system prompt as system messages (`You are ZCode, an interactive coding agent` ...). Top-level
fields equal: `model`, `tool_choice=auto`, `stream=true`, `stream_options.include_usage=true`.

Differing screen row (all but (c)): row 28, the footer below the input box.
- A: `enter send  f3 thinking  / commands  ...  prompt ~40 new in 0.0 s  gen 3000.0 tok/s  43 (0%)`
- B: `enter send  shift+enter newline  f3 thinking  / commands  ...  43 (0%)`
  B's reply has no stream timing fields (`head_ms`, `first_ms`, `answer_ms`, `pieces`): the
  session events carry no per-delta milliseconds, so the live statistics are not shown. The
  context meter is equal (B counts the newest `model_complete` usage, as A does).

## Files

| file | state |
|---|---|
| chat_runtime.rs | done: `ChatRuntimeInput`, `build_chat_runtime`, `ChatRuntime::spawn_prompt` (thread `polybius-runtime-turn-N` through `zc_rt::registry`), `runtime_switch_from_env`, `process_env`, `interrupt_turn` |
| chat_runtime_events.rs | done: `RuntimeTuiState` (implements `SessionEventHandlers`), `RuntimeView::apply` |
| chat_runtime_broker.rs | done: `ScreenBroker` (`PermissionBrokerPort`), activate/deactivate per turn |
| tests/runtime_loop.rs | done: 4 scenarios |
| chat.rs | `ChatOptions::runtime`, `--runtime` and `POLYBIUS_RUNTIME`, one USAGE line, `App::runtime`, `start_turn` branches to `start_runtime_turn` when on, `run` routes `NetEvent::Session`; nothing else changed |
| chat_client.rs | new variant `NetEvent::Session { turn, event }` |
| chat_state.rs | `Conversation::apply` ignores `Session`; `renumbered` carries it |
| chat_agent.rs, chat_approval.rs | unchanged |

## Runtime construction (what path B is built from)

- Provider: the screen's endpoint as one personal provider `personal:polybius`
  (openai-chat-completions, `baseUrl` = `--base-url`, `apiKey` = the screen's key or the
  placeholder `none`, so B sends `Authorization: Bearer none` where A sends no header), model =
  the screen's model; model rule: text in and out, tool calls, window 128000, option specs
  `reasoningLevel` (values `default`, map `{}`) and `maxOutputTokens` (max 32768, map `{}`), both
  required by the resolver and mapped to nothing so the body carries no option field.
- `configuredDefaultModelSelection` = that provider and model; `modelStreaming: on` as
  tui-prompt-handler.ts sets it. `titleGeneration` is not set (no title request).
- Configuration: `create_config` with `skip_user_config: true` (no user configuration file is read
  on this path), the session's working directory and HOME.
- cli storage root: `$HOME/.zcodium/cli` (product) or the test's scratch; subagent output root
  `<root>/subagents`. Observed in the tests: B creates only an empty `storage` directory.
- Built lazily at the first runtime prompt, never at start.

## Dep fields left at the runtime's default (None) in this first run

session_store (R-T18-1: `ScreenStore` keeps its SqliteSessionStore private; runtime turns are not
saved), session_mailbox_port, logger, workspace_hook_admission, workspace_hook_snapshot,
image_processor_port, pdf_document_port, artifact_store, mcp_port (no MCP), skill_port (the
configuration's skills are off: skip_user_config, no roots), subagent_port (runtime default),
permission_service (the runtime builds its own), model_io_dir, event_store (create_app's
default `InMemorySessionEventStore`), browser_control_port, provider_runtime_headers_port,
context_source_port. execution_port = the session's `exec.execution` (empty in tests),
file_system_port and http_client_port = the session's.

## Setters without a screen field (kept in `RuntimeTuiState`, not drawn)

- `setStatus`: the original's status line (`Ready.`, `Turn failed.`, `Response received`);
  the screen shows its own phase instead.
- `setLastError`: the error text; a failed turn is shown by the reply's `Failed` phase from
  `NetEvent::Ended` (the facade's error message, for example `Turn execution failed`).
- `setActiveTurnId`, `setModel`, `setThoughtLevel`: not shown.
- `setCacheStats`: cache hit statistics, not shown.
- `setNetworkRequests`: the original's network panel, not shown.
- `setQueuedInputs`: the runtime's pending inputs; the screen's queue is its own (`ui.queued`).
- `setContextUsage`: not shown directly; the reply's prompt and completion tokens come from the
  newest `model_complete` usage.
- `setModifiedFiles`, `setWorkflowMirror`: not implemented (absent, as the original allows).
- Mapped: `setMessages` (agent messages of the turn become the reply's text, thought and tool
  parts), `setLiveModelText` (the reply's streaming text), `setUsage` (kept; the counts shown
  are per request), `setTodos` (`Conversation::todos`).

## What path B does not do yet (compared with path A)

- No session saving (R-T18-1), no session reopen into the runtime (`--resume`, `/resume`,
  `/continue` reopen into the screen's loop only; the runtime starts empty each screen run).
- History: the runtime keeps its own history; turns run by path A in the same screen run are not
  in it, and B's turns are not in the screen's `history_messages`.
- Queued input while a turn runs goes to the screen's queue and starts as a new runtime turn
  after the end; the facade's `send_input` / `steer_turn` are not used.
- Compaction (`/compact` stays the screen's own command turn), built-in memory (XKS-Memory),
  subagents (runtime default port, untested), MCP, skills, notice turns and subagent message
  turns (still the screen's loop), title generation, model switching (`/model` after the runtime
  was built does not rebuild it), the configured provider path (`ScreenModel`) beyond base URL
  and key, the screen's sampling options (`--temperature`, `--top-p`, `--max-tokens`) and the
  stream live statistics.
- Tool rows carry no tool input (`ToolCall::input` is null) and no model result.

## Deviations

- `SessionEventApplier` is not used directly (R-T18-2); its pipeline is reproduced without
  `setLastEvent`.
- A cancelled permission request is answered `deny` with the requester's cancellation text
  (ScreenPrompter does the same), not an error.

## WAITS ON gates

None.
