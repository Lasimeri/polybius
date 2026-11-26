# Lane t1: the agent loop of `polybius chat` and its seams

Everything here is in crates/polybius/src (screen glue) unless a zc-core / zc-tui / zc-adapters
path is named. Slice A ships one tool (Read); the seams below are where Write, Edit, Bash, the
permission service and the approval and question panels plug in.

## 1. The turn loop (`chat_agent`)

- `TurnSpec { turn, endpoint, model, sampling, live_stats, messages, tools: ChatTools, fetch:
  Option<SharedFetch>, cancel: CancelToken, tx: Sender<NetEvent> }`.
  `messages` = the request prefix (`chat_session::request_prefix`) + the conversation history
  (`Conversation::begin_turn` returns both joined) + the user's message.
- `spawn_turn(spec)` runs `run_turn(spec)` on a `zc_rt::registry` thread named
  `polybius-turn-<n>`; `run_turn` is blocking and returns `TurnEnd` (tests call it directly).
- One step = one `zc_aisdk::stream_text` call through the OpenAI-compatible provider named
  `chat_session::PROVIDER_ID` (`"polybius"`), `max_retries 0`, `include_raw_chunks`, the tool set
  of `ChatTools::tool_set()`, `abort = cancel`. Live statistics: provider options
  `{"polybius": {"timings_per_token", "return_progress", "max_completion_tokens"}}` (spread into the
  body by the provider), raw chunks parsed with `chat_client::parse_chunk` for `prompt_progress` and
  `timings`, the response head time from the `TimedModel` wrapper around `do_stream`.
- Loop (turn-loop.ts / turn-model-step.ts): cancel check at the top of every step; request =
  `normalize_reasoning_history(spec.messages + record.model_messages())`; stream; tool calls are
  executed in order (`ChatTools::execute`); calls that come after Escape get
  `Tool execution cancelled`; no tool call: done, except an output-token-limit stop, which is
  continued up to 3 times with ZCodium's prompt
  (`zc_core::runtime::methods::turn_output_token_continuation`).
- Events to the screen (`chat_client::NetEvent`): `Head`, `Delta` (reasoning, text, usage,
  progress, timings, finish; `millis` counts from the current request), `StepStarted { sent_chars }`
  (steps after the first), `Part { change: PartChange }` (tool call, tool update, step finished,
  continuation), `Ended { end }`.

## 2. The parts model (`chat_parts`, `chat_state`)

- A reply (`chat_state::Reply`) holds `parts: PartList` and the live measurements of its current
  request (a new step starts them over; the previous request's prompt + completion tokens become
  `prior_prompt`).
- `PartList { parts: Vec<ReplyPart>, step, discarded }`; `ReplyPart { id, step, kind }`;
  `PartKind::{Thought(ThoughtTranscriptPart), Text(TextTranscriptPart), Tool(Box<ToolCall>),
  Continuation(String)}`; `ToolCall { view: ToolTranscriptPart, input: Value, result:
  Option<ModelToolResult { content, is_error }> }`.
- `PartList::apply(PartChange, &mut next_id)` is the only way parts change. The loop keeps its
  own `PartList` (for its next request) and the screen keeps one per reply; both get the same
  changes, so the history (`PartList::model_messages()`: per step an assistant message with
  reasoning, text and tool calls, then one tool message per answered call) is what was drawn.
- Thought ids are conversation-wide (`Conversation::part_ids`); `Ui::toggled` and F3 / click work
  on them (`chat_view::thought_row_at` returns the id).

## 3. Registering a tool (what to implement for Write)

- A tool is a `zc_core::tool::types::ToolEntry`: `declaration: ToolContractDeclaration` (input
  schema, permission spec, result budget, timeout, cancellation), `metadata: ToolMetadata` (name,
  description, `read_only`, `destructive`, `needs_approval`, `side_effect_scope`, ...),
  `handler: ToolHandler` (`Arc<dyn Fn(&Value, &ToolExecutionContext) -> Result<Value,
  ToolError>>`, `ToolError = Box<CoreError>`), optional `resolve_model_contract`,
  `validate_input`, `format_model_content`, `runtime_input_schema`. Model: `read_tool_entry()` in
  crates/zc-core/src/tool/handlers/read.rs.
- Offer it: `ChatTools::register(entry)`. The screen builds the tool set per turn in
  `App::start_turn` (chat.rs: `ChatTools::new(self.session.clone())`), and `ChatTools::new` lists
  the entries (today `vec![read_tool_entry()]`): add `write_tool_entry()` there.
- The definition sent to the model: `resolve_model_contract(&model_context)` when present, else
  `metadata.description` + `declaration.input_schema`; the order is ZCodium's
  (`zc_core::tool::provider_visible_order`). A test compares Read with ref/golden/req-001.json
  (`chat_tools::tests::the_read_definition_is_the_golden_one`); copy it for each new tool.
- Lookup at execution: by `metadata.name` or `aliases` (`ChatTools::execute`).

## 4. The execution path and the permission hook (`chat_tools`)

`ChatTools::execute(call, cancel, emit_event) -> ToolOutcome { result: ModelToolResult, patch:
ToolPartPatch }`, in call-runner order:

1. registry miss: `Tool not found: <name>`;
2. cancelled: `Tool execution cancelled`;
3. runtime schema (structural issues only): `<tool_use_error>InputValidationError: ...`;
4. `validate_input`: `<tool_use_error><message></tool_use_error>`;
5. **permission**: `gate.decide(&ToolPermissionRequest { call, entry, working_directory })` ->
   `ToolPermissionAnswer::{Allow, Deny { message }, Ask}`; on `Ask` the
   `ApprovalPrompter::ask(&request, cancel)` answers `Allow` or `Deny { message }` (no prompter:
   `Permission denied for <tool>`). `Deny.message` is what the model reads (error result);
   ZCodium's text for a plain denial is `Permission denied for <tool>`, for a denial with feedback
   the user's text.
6. handler with `ToolExecutionContext` (session's file-system port and read-file state, `cancel`,
   `emit_event`);
7. model content via `format_model_content`; empty: `(<tool> completed with no output)`; a
   handler error: its message (a `ToolCancelled` error or a fired token: the entry's
   `cancellation.user_visible_message`).

Hooks to set: `ChatTools::set_gate(Arc<dyn ToolPermissionGate>)` (slice A: `ReadOnlyGate`, which
allows read-only, non-destructive, no-approval tools and answers `Ask` otherwise) and
`ChatTools::set_prompter(Arc<dyn ApprovalPrompter>)`. Both run on the turn's worker thread.

## 5. Parking a step for the user (approval, question)

`ApprovalPrompter::ask` may block: the worker thread waits, the screen thread stays live. The
intended shape: the prompter makes a `zc_rt::latch::deferred::<ToolPermissionAnswer>()`, posts an
event carrying the request and the resolver to the screen (a new `NetEvent` variant; `NetEvent`
derives `Clone, Debug, PartialEq`, so wrap the resolver in a type with hand-written impls, for
example an `Arc<Mutex<Option<Resolver<_>>>>` compared by pointer), and waits with
`deferred.wait(cancel)`. The screen sets `Ui::panel` (section 6), routes keys to it, and resolves
on the user's choice. Escape cancels the turn token: `wait` returns `Err`, answer `Deny`, and the
loop ends the turn at its next check.

## 6. A panel in place of the input box (`chat_view`)

`Ui::panel: Option<BottomPanel { title, border: Role, rows: Vec<(String, Role)> }>`. While it is
`Some`, `chat_view::build` draws a rounded box of `rows.len() + 2` rows where the input box was
(the status row and the square stay). Keys: add a branch at the top of `App::key` (chat.rs) that
handles the panel while `self.ui.panel` is set. Test:
`chat_view::tests::a_panel_takes_the_place_of_the_input_box`.

## 7. Progress while a handler runs

`ToolExecutionContext::emit_event: Option<ToolEventEmitter>` (`Arc<dyn Fn(SessionEvent)>`, the
TypeScript `emitEvent`). The loop passes `chat_agent::progress_sink(tx, turn, call_id)`: a
`tool_call_progress` event of that call (Bash's `emitProgressEvent` payload) becomes the row's
`output` (`outputPreview`, else `stdoutTail` and `stderrTail`). Other event types are ignored
there; add branches in `progress_sink`. Cancellation: the handler polls or blocks on
`context.cancel` (a `zc_rt::CancelToken`; Escape fires it).

## 8. The tool row

`zc_tui::app_model::ToolTranscriptPart { detail_lines, error, output, result_display, status,
title, tool_call_id, tool_name }`; the title and summary rows come from
`zc_tui::app_tool_transcript::build_tool_transcript_projection` (`ChatTools::new_call`). A result
reaches the row as `ToolOutcome.patch` (`ToolPartPatch { status, error, output, result_display }`)
through `PartChange::ToolUpdate`; `zc_tui::app_tool_components::tool_transcript_part_rows` draws
it (title, detail rows, `result_display.lines` with diff tones, up to 8 `output` rows, the error),
`chat_tool_view::role_of` maps tones to theme roles. Edit's diff: fill `patch.result_display`
(`ToolResultDisplay { lines: [ToolResultDisplayLine { text, tone }], ... }`); Bash's output:
`patch.output` or progress events.

## 9. File system

`zc_adapters::fs::index::NodeFileSystemAdapter` (the `FileSystemPort` of `ChatSession`). Its
read side is ported; `create_directory`, `write_text_file` (atomic, mode kept, symlinks refused,
expected revision checked) and `remove_file` are already there too, below the read functions.
`search_files` / `search_text` answer `unsupported` until Glob and Grep come.

## 10. System prompt

`chat_session::request_prefix(PrefixInput)` builds, with the ported
`zc_core::context::builder::ContextBuilder`, one system message (the leading system blocks joined
without separator, as the OpenAI-compatible adapter does) and the `context_prefix` meta user
message (`# agentsMd` with the home instruction file as `user default instructions`, then
`# currentDate`). `--system TEXT` / `/system TEXT` is ZCodium's custom system prompt (replaces the
default body). The builder is pinned against req-001's system message
(`zc_core::context::builder::tests`).
