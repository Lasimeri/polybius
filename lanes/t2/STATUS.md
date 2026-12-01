# Lane t2 status -- 2026-12-01 (tenth brief: compaction stage 1 BUILD; design = Brief 6 below)

## Brief 10 (lanes/t2/BRIEF-10.md): compaction stage 1 -- part 1 IN PROGRESS
Probes: `lanes/t2/compact_pure_probe.ts` (`./x js lanes/t2/compact_pure_probe.ts`, printout
lanes/t2/scratch/gen/pure-probe.txt, 66 lines: summary cleanup, read-file reminders, round
selection, overflow reselection, truncation, post entries) and `lanes/t2/gen_compact_prompt.ts`
(generates the three prompt constants from the original's source; control: they join to
`buildCompactPrompt(undefined)`, 5,977 units; printout lanes/t2/scratch/gen/compact_prompt_consts.rs.txt).
Piece 1a DONE (zc-core, `ZC_LANE=t2 ./x test -p zc-core compact`: 25 passed, 0 failed; clippy 0):
- compact/rounds.rs, policy.rs, manual.rs, prompt.rs, index.rs: whole files. Pinned: P.threshold
  (6 configs + 4 of compact-policy.test.ts), P.decide, P.estimate, P.prompt (5,977 units, two
  U+2014 as escapes, trailer 172, instructions +49), P.summaryMessage (497, one U+2014), format.*.
- runtime/helpers/compact_selection.rs (generic over trait `CompactRuntimeEntry`: role, prefix,
  attachment, provider messages, plain user; the error walk = `PromptTooLongCause { texts }`),
  compact.rs (phase/reason by trigger, failure reason, post entries via `CompactPostEntry::
  invalidated`), compact_post_reminders.rs (returns `PostCompactReminder {source, content}`),
  compact_preservation.rs (`select_persisted_compact_tail` over `PreservableMessage {id, role}`
  given by the caller; SYSTEM_REMINDER_PERSISTED_SOURCES copied: system-reminder/source.ts is
  not ported and not mine).
- Not ported (reason): microcompact.rs and helpers' maybeLocalMicrocompactRuntimeEntries (off in
  the original app); compact_media.rs (the screen sends no media); the truncation retry's logger.
- Deviation found while pinning: none in behaviour. Notes: `formatCompactSummary` replaces with an
  expression WITHOUT a group, so "$1" in a summary stays literal (probe format.* case).
Piece 1b DONE (zc-core runtime/methods; `./x test -p zc-core compact`: 37 passed, 0 failed;
clippy 0; fmt applied; no non-ASCII byte in any of the 12 files):
- compact_summary_model_request.rs: `CompactSummaryModel<M>` port (`stream_text` folds the stream
  and reports the original's stream checks + `committed_content_block`; `generate_text`), the
  fallback rule (no fallback on cancel, overflow, media, setup failure, committed content),
  `CompactRequestError` (message, chain messages, markers, gap texts, core type, retryable,
  cancelled, media, setup), and model-errors.ts' overflow rules (`is_model_context_exceeded_
  {error,marker,message}`; that file is not ported and not mine, so they live here).
- compact_active_helpers.rs: tool-use/empty-summary errors (`Box<CoreError>`), prompt-too-long
  error, finish-reason overflow (incl. empty `length` answer), `create_model_context_exceeded_
  finish_error` ("Model request exceeded the provider context window.").
- compact_active.rs: `compact_active_conversation(host, input, cancel)` over trait
  `CompactActiveHost<E>` (request messages, model, max output, timeline upsert, usage record,
  post reminders, summary entry, persisted tail, persist summary, latest message id, ids, time).
  Timeline payload = compact-persistence.ts `buildCompactTimelinePayload`. Tested with a scripted
  host: manual (all rounds, 12 request messages, boundary 9 summarized, kept 0), auto (keeps last
  round, attempts 1/3, willRetrigger), B4 (6 requests, started 1/3, retrying 2/3 and 3/3 with the
  reason, failed 3/3), D1 skip, D3 model error (2 requests), D4 tool call, D5 empty summary,
  summary overflow (manual marker; auto keeps 2 rounds, kept 4; 4 overflows -> "Conversation too
  long to compact automatically..."), cancel (before start: no row; during: interrupted + reason).
- Deviation (recorded): `preCompactDiscoveredTools` is always [] (no tool search on the screen);
  the error is `CompactActiveError::{Cancelled(reason), Failed(CompactFailureError)}`.
- Not ported (reason): methods/compact.ts (`executeManualCompact`, `autoCompactIfNeeded`,
  `reactiveCompactAfterContextExceeded`, the provider-usage token override): runtime glue over
  events and RuntimeMessageEntry; its decisions go into polybius chat_compact.rs (CompactPolicy)
  as designed. compact_persistence.rs (rows) and agent/compact_session.rs (reopen from the
  boundary): the screen's store is chat_store.rs, where part 2 puts them. compact_log_context.rs,
  context_usage_log_compact.rs (logging/telemetry), microcompact*.rs, compact_media.rs.
Piece 2a DONE (polybius; `./x test -p polybius`: 203 passed, 0 failed over 9 test binaries,
of which chat_compact 7; clippy 0; fmt applied):
- chat_compact.rs: `parse_compact_command` (TUI regex then core rule; P.parse 7 cases + 1),
  `context_window(option, n_ctx)`, `parse_context_window_option`, `auto_threshold(window,
  max_output)` with the D6.1 floor (8,192 -> 4,096; 40,000 -> 20,000; others = P.threshold),
  `compact_messages` (aisdk -> CompactModelMessage: one message per tool result, calls outside
  content, reasoning kept, no media), `provider_usage_override` / `context_tokens` (B2 measure
  970,012), `CompactPolicy` (`begin_turn`, `decide(DecideInput) -> Decision {compact, reason,
  tokens, threshold, rapid_refill_blocked}`, `record_success`, `record_failure`,
  `tool_batch_done`, `take_reactive_attempt`, `evaluate_rapid_refill`), `rapid_refill_error_text`,
  `request_error` / `is_context_overflow(message)` (P.overflow), `separator_row(status, attempt,
  max, command, width)` (CompactTimelineRow's arithmetic; labels copied from zc-i18n en-US because
  polybius does not depend on zc-i18n), status constants.
- Deviation found while porting: the original does NOT read the response body for the overflow
  rule (`responseBody` is no key it walks; probe P.overflow.badRequestOnly false), so
  `is_context_overflow` takes the error message only.
- chat_store.rs title (coordinator decision): `clean_generated_title` now accepts a title only
  when the answer holds the `{"title": ...}` object (bare or fenced, after `<think>` removal);
  else `None` (first-input title stays). The original's cleanup stays as
  `clean_generated_title_as_original` with its 35 pinned cases; the test also checks the screen
  rule on all 35 plus 2 more. Recorded deviation.
NOT BUILT yet (next piece, stopped here for context): the screen's `compact(...)` host
(`CompactActiveHost` over zc-aisdk stream/generate with the turn's tools, the screen's entry type
implementing `CompactRuntimeEntry`/`CompactPostEntry`, reminders: agent listing, plan file,
read-file state), chat_store.rs `TurnRecorder::compact_timeline`, `compact_summary`,
`ScreenStore::begin_compact_turn`, the boundary in `load` (+ recoverInterruptedCompactTimelines),
rewind `file_only` before a boundary, fork copying pre-compaction messages, the scratch-database
tests against probe rows (A3, B2, C2, A6, B4, D6), and R23b in full.


## Brief 6 (lanes/t2/BRIEF-6.md + update 09:32): context compaction -- DESIGN WRITTEN, STOPPED
Nothing is built. Probe `lanes/t2/compact_probe.ts` (`HOME=$PWD/lanes/t2/scratch/compact-home ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t2/compact_probe.ts`; refuses unless HOME, os.homedir() and
the workspace are under lanes/t2/scratch; real bootstrap app, scripted model, real file db, a
logger keeping the `compact.*` events; printout masked to lanes/t2/scratch/compact-out/<stamp>.txt).
Verified run: stamp 1796139724167 (1,035 lines, 529 entries; 5 thrown, all expected: C3, D3-D6).
Part P runs the original's pure functions; A manual `/compact` + rewind + fork + reopen; B auto
before a turn (provider usage) + auto failing 3 times; E auto mid-turn; C endpoint overflow
(llama.cpp's error text); D nothing to compact, failures, Escape, `/compact` twice; F todos and plan
mode. The test registry's model: window 1,000,000, output max 1,000,000 -> threshold 966,000, so an
answer with usage 970,000 triggers.

### Pinned: the two mechanisms and their difference
- Microcompaction: replaces the CONTENT of older tool results (Read, Bash, Grep, Glob, WebFetch,
  WebSearch, Edit, Write, ApplyPatch; not error results, not media) by "[Old tool result content
  cleared]", keeping the newest 5 tool batches, when idle > 60 min since the last answer or the
  estimate >= min(floor(0.9 x threshold), threshold - 2,000) (153,720 for 204,800; P.threshold),
  and only if >= 256 tokens are saved; no model call, no summary. OFF in the original app: on only
  when `config.compact.microcompact.enabled === true`, which nothing sets; every request of every
  run logs `compact.micro.skipped` reason `disabled`.
- Full compaction: one model request writes a summary; the history the model sees is replaced by
  the context prefix + summary + (auto/reactive only) the last round kept verbatim + reminders.

### Pinned: triggers
- Threshold (P.threshold) = max(0, W - min(min(O, 21,000), W) - 13,000), W = the model's window
  (200,000 when unknown), O = the model's output max (32,000 when unknown): 204,800 -> 170,800;
  204,800 with O 4,096 -> 187,704; unknown -> 166,000; 8,192 -> 0 (compacts before every request
  once 2 rounds exist).
- Measure (B2 log `compact.auto.started`): tokenSource provider_usage = input + output tokens of
  the latest committed answer (970,000 + 7 = 970,007) + estimate of the messages after it (+5) =
  970,012 >= 966,000. Without such usage (right after a compaction; C2 next check) the estimate:
  sum over messages of ceil(chars / 3), reasoning and tool-call name + JSON input counted
  (P.estimate: 30 chars -> 10).
- Checked before EVERY model request: step 0 phase pre_request (B2: sequence `summary main`),
  later steps mid_turn (E2: `main summary main main`). Needs >= 2 assistant-started rounds and one
  assistant message outside the context prefix (D1 fresh session: "Context is up to date; no
  compression needed"; the same check makes `/compact` right after a compaction a skip, D7.again),
  and < 3 consecutive failures (P.decide.breaker). Rapid refill (code): the 3rd compaction in a row
  with fewer than 3 tool batches since the previous one fails the turn with "Autocompact stopped
  because the context refilled within fewer than 3 tool turns after compaction 3 times in a row. A
  file or tool output may be too large. Read it in smaller chunks, or start a new session."
- Manual (P.parse): the core takes trimmed "/compact" or "/compact " + instructions (trimmed;
  empty = none). The TUI maps `/^\/(?:compact|compress)(?:\s+([\s\S]*))?$/iu` to "/compact <instr>"
  first, so "/COMPACT", "/compact\tfoo", "/compress keep it short" work there; "/compactx" is a
  prompt. Its own turn: answer "Compacted" (A3) or "Context is up to date; no compression
  needed" (D1); the command text is NOT a message row (input_history row only).
- Overflow (P.overflow, C2): llama.cpp's HTTP 400 "request (N tokens) exceeds the available
  context size (M tokens), try increasing it" is recognized (message holds "context"+"exceed"); a
  bare "Bad Request" is not. Reactive compaction once per model step, then the same request again
  (C2 `main summary main` -> "Three."). A second overflow in that step fails the turn: "Model
  request exceeded the provider context window." (type model_context_exceeded, C3).

### Pinned: the summary request
- Messages: the same leading messages as a turn request (system prompt, skills listing, agentsMd
  context), the selected rounds, then a user message `buildCompactPrompt` (5,977 UTF-16 units, two
  U+2014; instructions add "\n\nAdditional Instructions:\n" + the instructions before the 172-unit
  trailer, P.prompt). Selection: manual = ALL rounds (A3: 15 messages); auto and reactive keep the
  last assistant-started round out of the summary (B2 kept [answer "Read done.", prompt "Continue
  please"]; E2 kept [Read call, its result]; C2 kept [answer "Two.", prompt "Third"]).
- Tools: the turn's whole tool list (28 in the probe), toolSearchEnabled false; options
  {maxOutputTokens 20,000, reasoningLevel = the turn's}. (A normal request's maxOutputTokens is
  window - estimate - 1,000: A4 992,911.)
- Transport (code + D3/B4 logs): streamed first; on a stream failure one non-streamed retry (log
  `compact.summary.stream_to_non_stream_fallback`) unless cancelled, overflow, media, an HTTP setup
  rejection, or content already committed.
- Auto: up to 3 attempts (B4: 6 summary requests = 3 x (stream + fallback), timeline `retrying`
  2/3 and 3/3, then `failed` reason "summary endpoint down"); the turn then GOES ON with the
  uncompacted history ("B4 done anyway."), failure count 1.
- Manual failures fail the command turn with "Compact failed" (type unknown_error): model error
  (D3), a tool call in the answer (D4; code text "Tool use is not allowed during compaction"),
  empty summary (D5; code text "Failed to generate compact summary"); the timeline row keeps the
  real reason (D3 "summary endpoint down"). Escape (D6): "Turn was cancelled.", timeline
  `interrupted` reason "user escape".
- The summary request itself overflowing (code): auto/reactive keep one more recent round per
  retry (llama.cpp's text has no "N tokens > M" gap); manual drops the oldest 20% of rounds per
  retry (marker "[earlier conversation truncated for compaction retry]"), at most 3 times, then
  "Conversation too long to compact automatically. Try /compact again after narrowing the active
  context."

### Pinned: the conversation after
- A4 (after manual): prefix + summary message + the FULL agent listing again + one read-file
  reminder per recently Read file ("Called the Read tool with the following input:
  {"file_path":"..."}\nResult of calling the Read tool:\n<n>\t<line>..."; newest 5, each <= 5,000
  approx tokens, 50,000 total, else "Note: <path> was read before the last conversation was
  summarized, but the contents are too large to include. Use Read tool if you need to access it.")
  + the new prompt. B2 order: summary, kept "Read done.", agent listing, kept "Continue please",
  read-file reminder. E2: summary, kept Read call + result, agent listing. C2: summary, "Two.",
  agent listing, "Third". C3: an earlier summary is summarized like any user message.
- Summary message (P.summaryMessage, 497 units, one U+2014): "This session is being continued from
  a previous conversation that ran out of context. The summary below covers the earlier portion of
  the conversation.\n\n" + formatCompactSummary (first <analysis>..</analysis> removed,
  "<summary>x</summary>" -> "Summary:\n" + x trimmed, blank-line runs collapsed, trimmed) +
  "\nContinue the conversation from where it left off without asking ...".
- Plan mode: the full plan-mode reminder follows (F3.m7). Todos stay (store); no todo reminder
  right after (the rule counts turns over the compacted entries). Read-file state is cleared and
  project memory recall reset (code). An approved plan file `<workspace>/.zcode/plans/plan-<session
  >.md` returns as a `plan_file_reference` reminder (code; ported: helpers/plan_file_continuity.rs).
  Media: only stripped on a media-too-large retry (the screen sends none).
- Meter: the result's projection.contextUsed = truePostCompactTokenCount after a compaction (A3
  6,085; F2 6,012); after the next answer its input + output (16).

### Pinned: the store and reopen
- A3 (manual) writes: a timeline assistant message (semantics timeline_event, providerVisibility
  hidden) with parts `timeline` {timelineType context_compaction, display separator, status,
  operationId cmp_<uuid>, trigger, phase, compactReason, boundaryId, summaryMessageId, pre/post/
  truePost token counts, attempt, maxAttempts, reason, time} and `compaction` {auto, trigger,
  phase, compactReason, operationId, timelineStatus, timelineDisplay, replace, ..., tail_start_id},
  written `started` and rewritten (same ids) `completed`/`skipped`/`failed`/`interrupted`; the
  summary user message (summary {title "Compact summary", body = formatted summary, diffs []},
  semantics compact_summary, uiVisibility hidden, providerVisibility visible) + synthetic text part
  (the summary message) + `compaction` part with compactBoundary {boundaryId compact_<uuid>,
  preCompactDiscoveredTools [], trigger manual, phase standalone_turn, compactReason
  user_requested, summarySource model, preCompactTokenCount 6,013, postCompactTokenCount 940 (=
  the summary answer's total tokens), truePostCompactTokenCount 6,085, summarizedMessageCount 9,
  keptMessageCount 0, lastSummarizedMessageId, summaryMessageIds, customInstructions true, traceId,
  turnId}; one message per reminder. Delta: message +4, part +6, model_usage +1, turn_usage +1,
  input_history +1, NO session_entry. Skip (D1): the timeline message only. Failure (D3): timeline
  message + model_usage.
- Reopen (A6): the model gets prefix + summary + its reminders + everything after the boundary;
  nothing before it (agent/compact-session.ts: from the boundary message on, a kept segment
  head..tail inserted after the anchor).
- Rewind after (A5): a checkpoint before the boundary -> answer "Rewound workspace to checkpoint
  <id>: restored 1 file. Workspace files were restored; conversation history stayed at the
  compacted context." and notice line "strategy: file_only" (contracts rewind evaluateRewindTarget:
  target covered by a compaction). Fork from it copies the ORIGINAL pre-compaction messages up to
  the target prompt (A5.fork.messages: user_prompt, timeline_event, fork_notice).
- Subagent children (code, runtime/methods/subagent.ts:277): the child runtime config has no
  `compact` key, so a child auto- and reactive-compacts with the same policy and its model's
  window, rows in the child session; a child has no `/compact`.

### Design: the smallest faithful first stage (proposal)
Manual `/compact [instructions]` (+ the TUI's `/compress` mapping), automatic before every request
(pre_request and mid_turn), reactive on the endpoint's overflow error, the original's rows,
reopen from the boundary, rewind `file_only` after a boundary, the separator row, status texts and
meter; children through the same loop. The window is the endpoint's `meta.n_ctx`
(`Conversation::context_window`, llama.cpp slot n_ctx), else 200,000; O = `--max-tokens` else
32,000 (so 170,800 on the user's 204,800 server).
- zc-core (pure ports, tested against the probe): compact/policy.rs, manual.rs, prompt.rs,
  rounds.rs (owned by t1/t3 today: request R23a), runtime/helpers/compact_selection.rs,
  compact_post_reminders.rs, compact_preservation.rs, compact.rs (mine).
- `crates/polybius/src/chat_compact.rs` (lane t2) offers:
  `parse_compact_command(line) -> Option<Option<String>>` (the TUI regex, then the core rule);
  `auto_threshold(window: Option<u64>, max_output: Option<u64>) -> u64`;
  `context_tokens(history: &[ModelMessage], last_answer: Option<LastUsage>) -> TokenCount`;
  `CompactPolicy` (per ChatSession: consecutive failures, rapid-refill tracking; `decide(..) ->
  Decision {compact, reason, tokens, threshold}`, `record_success`, `record_failure`,
  `tool_batch_done`); `is_context_overflow(error_text) -> bool`;
  `compact(job: CompactJob, port: &dyn SummaryPort, progress: &mut dyn FnMut(TimelineChange),
  cancel) -> Result<Compacted, CompactFailure>` (selection by trigger, prompt, the summary request
  with the turn's tools, 20,000 output, stream then non-stream fallback, auto 3 attempts, overflow
  reselection, tool-call/empty checks, the new history = summary message + kept round + reminders,
  boundary payload and token counts); `separator_row(status, width) -> String` (the original's
  dashes, labels from zc-i18n en_us.rs:314-354).
- chat_store.rs (lane t2): `TurnRecorder::compact_timeline(&TimelineState)` (upsert of the
  timeline message), `TurnRecorder::compact_summary(&Compacted)` (summary + text + compaction part
  + reminder messages in one transaction), `ScreenStore::begin_compact_turn(session, command)`
  (input_history, turn_usage, lastOutcome; no message for the command); `load` ->
  `RestoredItem::Compaction {..}` and the model history from the last boundary (a started/retrying
  row left by a killed screen read as interrupted, recoverInterruptedCompactTimelines);
  `rewind` -> strategy `file_only` + the extra answer sentence when the target precedes the
  boundary (today fixed `active_chain`, chat_store.rs:57/4269/4300); fork copies compaction parts.
- Lane t3 (R23): `/compact`, `/compress` in chat.rs (queued like a prompt while a turn runs);
  chat_agent::turn_loop calls `CompactPolicy::decide` before every request and `compact` when
  told, reactive on `is_context_overflow` once per step; chat_state.rs `Item::Compaction` (drawn as
  the separator row; `history_messages` starts at the last completed one) and a mid-turn marker in
  chat_parts.rs PartList; reminder history and read state reset; chat_view.rs status texts
  ("Compressing context...", "Conversation compacted.", "Context compression failed.") and the
  meter = truePostCompactTokenCount until the next answer.
Out of the first stage: microcompaction (off in the original app, no visible effect), tool-search
announcement and discovered tools (no ToolSearch/DeferredToolCall on the screen), media stripping
(no media), session_memory/partial triggers and goal compaction (not reachable from `/compact`),
telemetry and log events, the v4 projection's own 200,000 window (the screen shows n_ctx).
Size of the original involved (TS lines): policy 160, manual 166, prompt 165, rounds 35,
compact-selection 419, compact-post-reminders 126, compact-preservation 59, helpers/compact 188,
compact-active 783, compact-active-helpers 128, compact-summary-model-request 429,
compact-persistence 381, compact-session 87, methods/compact 468 (runtime glue mostly).

### Decisions for the coordinator
- D6.1 Window: n_ctx of `/v1/models` (slot n_ctx), else 200,000; a `--context-window` flag?
  Windows below 34,000 give threshold 0 (compaction before every request): keep the original's
  arithmetic or floor it.
- D6.2 Tools in the summary request: the original sends the turn's whole set (a call fails the
  compaction). Keep (same request prefix, so llama.cpp can reuse the slot's cached prompt: my
  inference, not measured) or send none.
- D6.3 Summary transport: streamed with one non-streamed fallback (original) or streamed only.
- D6.4 Overflow reselection/truncation of the summary request in stage 1 (recommended: a reactive
  compaction's summary request carries almost the same history and overflows too without it).
- D6.5 Mid-turn compaction in stage 1 (recommended; needs the PartList marker of lane t3).
- D6.6 "Ctrl-R to retry /compact" on a failed or interrupted row: bind Ctrl-R, or show the text
  only, or drop the suffix.
- D6.7 Reopened transcript: draw the turns before the boundary (the model does not get them) or
  start the transcript at the separator.
- D6.8 Ownership: zc-core compact/{policy,manual,prompt,rounds,index}.rs (t1/t3 lists) and
  zc-tui app_compact_timeline.rs (t3 list) to lane t2, or lane t3 ports them.
- D6.9 The original caps every normal request's output at window - estimate - 1,000 (A4); the
  screen sends no cap unless `--max-tokens`. Not compaction; leave as it is?

### Code reading (kept; superseded where the pins above differ)
- Policy (code, core/src/compact/policy.ts): window = model.properties.contextWindow, else
  DEFAULT_COMPACT_CONTEXT_WINDOW 200_000; output reserve = min(maxOutputTokens ?? 32_000, 21_000)
  where maxOutputTokens = resolveNormalRequestMaxOutputTokens(model max) = model max else 32_000;
  effective = window - reserve; threshold = effective - AUTOCOMPACT_BUFFER_TOKENS 13_000.
  For a 204,800 window: 204_800 - 21_000 - 13_000 = 170_800. Compact when tokenCount >= threshold,
  enough messages (>= 2 assistant-started rounds after dropping system and `<system-reminder>`
  user messages, and one assistant), and consecutive failures < 3 (circuit breaker).
- Token count (code): the latest committed assistant's provider usage (contextUsageTokens ??
  inputTokens) + estimate of the messages after it; else estimate = sum over messages of
  ceil(chars / 3) (ESTIMATED_TOKEN_CHAR_DIVISOR 3; reasoning text counted; tool call name + JSON
  input counted).
- Microcompaction (code, compact/microcompact.ts, runtime/methods/microcompact.ts): replaces old
  tool results of Read, Bash, Grep, Glob, WebFetch, WebSearch, Edit, Write, ApplyPatch with the
  text "[Old tool result content cleared]", keeping the newest 5 groups; OFF unless
  `config.compact.microcompact.enabled === true` (the bootstrap app never sets `compact`).
- Where (code, turn-loop.ts:83-121): before EVERY model request of a turn: microcompactIfNeeded,
  then autoCompactIfNeeded (phase pre_request at step 0, mid_turn later). Rapid-refill breaker
  (turn-loop-state.ts): a compaction fewer than 3 completed tool batches after the previous one
  counts; the 3rd such in a row throws "Autocompact stopped because the context refilled within
  fewer than 3 tool turns after compaction 3 times in a row. A file or tool output may be too
  large. Read it in smaller chunks, or start a new session." Auto: up to 3 attempts of the
  summary request (retry on a retryable error), timeline status `retrying`.
- Reactive (code, turn-model-step.ts:821): a model request failing with a context-exceeded error
  (markers context_exceeded, context_length_exceeded, context_window_exceeded,
  model_context_window_exceeded, prompt_too_long, model_context_exceeded; or a message holding
  "context"+"exceed", "context"+"too long", "prompt"+"too long"; or finish reason with such a
  marker) compacts once per model step (trigger reactive) and retries the request. llama.cpp
  (desktop source f5b9bd3, server-context.cpp:3136) answers HTTP 400 type
  exceed_context_size_error "request (N tokens) exceeds the available context size (M tokens),
  try increasing it": matched by the message rule; its form has no "N tokens > M" so no token gap.
  llama.cpp `/v1/models` meta.n_ctx = slot_n_ctx (server-context.cpp:5064): what the screen reads.
- `/compact [instructions]` (code, runtime/helpers/commands.ts): trimmed input "/compact" or
  starting "/compact " (instructions trimmed, empty = none); the TUI also maps `/compress`
  (app-compact-timeline.ts, case-insensitive). Manual = one attempt, phase standalone_turn,
  reason user_requested, its own turn (input model-only).
- Summary request (code, compact-active.ts): messages = context prefix + the selected rounds +
  a user message `buildCompactPrompt(instructions)` (NO_TOOLS_PREAMBLE + BASE_COMPACT_PROMPT +
  "\n\nAdditional Instructions:\n<instr>" + NO_TOOLS_TRAILER, prompt.ts, holds U+2014); tools sent
  = the turn's tools minus ToolSearch/DeferredToolCall when tool search is off (none if > 100);
  output limit min(model max ?? 32_000, 20_000, model max); a tool call in the answer fails it
  ("Tool use is not allowed during compaction"); empty summary fails ("Failed to generate compact
  summary", retryable). Selection (compact-selection.ts): manual summarizes ALL rounds, auto and
  reactive keep the last assistant-started round verbatim (when there are 2 or more).
- After (code): history = context prefix + summary user message ("This session is being
  continued from a previous conversation that ran out of context. The summary below covers the
  earlier portion of the conversation.\n\n" + formatted summary (analysis removed, "<summary>..."
  -> "Summary:\n...") + "\nContinue the conversation from where it left off without asking ...")
  + preserved round + reminders: agent listing, approved plan file, up to 5 recently Read files
  (<= 5,000 approx tokens each, 50,000 total, else a "Note: <path> was read before ..." line),
  tool-search announcement. readFileState cleared; project memory recall reset.
- Store (code, compact-persistence.ts): user message (summary {title "Compact summary", body},
  semantics kind compact_summary, uiVisibility hidden, providerVisibility visible) + text part
  (synthetic) + `compaction` part with `compactBoundary`; reminder messages; an assistant
  timeline message (timelineType context_compaction, status started -> completed/skipped/failed/
  interrupted) with its own `compaction` part. Reopen (agent/compact-session.ts): messages from
  the last boundary message on, the preserved segment (head..tail ids) inserted after it.
- TUI (code, i18n en-US + app-transcript-components.tsx): one separator row
  `-----  <label>  -----` with labels "Compressing context", "Retrying context compression (a/m)",
  "Context compressed", "Context is up to date; no compression needed", "Context compression
  failed", "Context compression interrupted", plus " | Ctrl-R to retry /compact" when failed or
  interrupted; status texts "Compressing context...", "Conversation compacted.", "Context
  compression failed.". zc-i18n already holds these texts (en_us.rs:314-354).

## Brief 9 (lanes/t2/BRIEF-9.md), part 1: the three small pieces -- BUILT, tested
Checks 2026-12-01: fmt-mine clean; clippy-mine -p polybius 0 findings; mine -p polybius 0 errors
0 warnings (whole build); ./x test -p polybius: lib 97 (chat_store 28: 25 before + 3 new),
agent_loop 30, approval 23, bash_tool 19, file_tools 3, home_file 3, tools 3 = 178 passed, 0 failed.
- Counter (coordinator's decision, recorded deviation): `ScreenStore::open` raises the process-wide
  `runtime_command_<n>` sequence to the ledger's highest `<n>` (`raise_runtime_command_sequence`,
  read-only query, best effort). Test `the_runtime_command_counter_counts_on_after_the_ledger` (two
  opens of one scratch db: the second run's id is above the first run's row, both rows kept).
- R17b store side: `ToolResultFields { serialization, display, read_file_state, perf }` (all
  `Option<Value>`, the original's shapes) and `TurnRecorder::tool_settled_with(call, result, &fields)`
  (`tool_settled` = no fields, unchanged). Part metadata = tool-part-metadata.ts
  `completedToolPartMetadata`: `schemaVersion`, `display`, `serialization` (rebuilt: truncated,
  originalBytes, returnedBytes, budgetStrategy, artifactPath when truthy), `readFileState`; usage:
  output_bytes = returnedBytes, truncated, exit_code = perf.detail.command.exitCode (turn-tool-usage.ts,
  usage-observability.ts). Restore: `RestoredTool::{display, read_file_state}`,
  `LoadedSession::read_file_states()`. `RestoredPart::Tool` now holds `Box<RestoredTool>` (clippy
  large_enum_variant; field access in chat_state.rs and agent_loop.rs unchanged, both compile and
  pass). Test `result_fields_are_saved_and_restored_as_the_original` (the inventory's Read row and
  second Bash row byte-equal with a placeholder path; usage rows; restore).
  Finding: the inventory run has NO `display` in any completed part (Write included): the
  original's Write/Edit result carries no display in that harness; only MCP results build one in
  tool-part-metadata.ts. `perf` is read from `result.performance` (the R17b name is kept).
- Queued prompts: `ScreenStore::admit_queued_prompt(session, running_turn_id, text) -> ledger id`
  (`pending_<turn id>_<n>`, n per session in this run from 1; row sendText|queue|{text}|admitted),
  `TurnRecorder::turn_id()`, `TurnRecorder::queued_prompt(facts, text, ledger_id)` (the prompt
  message + part written with the promotion in one transaction, `promote_session_input`),
  `ScreenStore::settle_queued_prompt(session, id, QueuedPromptEnd)` (UserRemoved =
  cancelled/user_removed, TurnCancelled = cancelled/turn_cancelled, TurnFailed =
  cancelled/turn_failed, SessionResumed = discarded/session_resumed); `load` already sweeps rows left
  admitted. Test `queued_prompts_go_through_the_session_input_ledger_as_the_original`.
  Pinned: inventory rows P6/P13 (ids, kind, delivery, payload, sequences, resume sweep);
  steering.ts/events.ts for the reasons (code reading, not run). Deviation: the original's TUI
  queue promotes through its v4 protocol layer, whose prompt row carries `metadata.inputIntent` and
  an anchor `sourceCommandId`; not pinned, not written (the screen has no intent object).
  "Back into the input box" is the original's `user_removed` = status `cancelled`, not `discarded`.

## Brief 9, part 2 build (coordinator 09:17: D9.1-D9.4 decided) -- BUILT, tested (STOP: report)
Checks 2026-12-01: fmt-mine clean; clippy-mine 0 findings in zc-core and polybius; mine 0 errors
0 warnings (whole build); zc-core lib 191 passed (5 new); polybius 185 passed, 0 failed (lib 100:
chat_store 31 = 28 + 3 new: `checkpoints_are_taken_listed_and_rewound_as_the_original_with_the_d93_check`,
`a_fork_copies_the_conversation_and_restores_the_file_as_the_original_with_the_d93_check`,
`a_subagent_response_is_saved_and_reopened`). Every test file and snapshot is in a scratch root
beside the test executable (`chat_store_scratch/<name>-<pid>-<ms>/{cli/db,cli/artifacts,project}`).
- Fork (`ScreenStore::fork_from_checkpoint(facts, target)`): the probe's rows (session row, 1
  entry, copied messages with forkOrigin and mapped parentID, `session_fork` timeline part with
  the original's part id form, fork_notice with the original's `runtimeMessage.source`
  `rewind_notice`), D9.3 refusal named in the answer; restoredFileCount counts restored files only.
- Lane t3's R21: `TurnRecorder::subagent_message(facts, text, &SubagentMessageIds, mid_turn)`;
  shapes from the original's code (synthetic-notice-metadata.ts, runtime-reminders.ts,
  projection-anchor.ts), NOT run on the original (a probe needs a background subagent answering
  with RespondToCoordinator; not done for context). Idle form reopens as a reply starting with its
  reminder (no new RestoredItem: it would break chat_state.rs's exhaustive match).
- The six other skeletons (rewind.rs, rewind_message.rs, session_fork.rs, stable_fork_boundary.rs,
  file_rewind.rs, workspace_checkpoints.rs) now name what is built where and what is not ported.
- zc-core done, tested (5 tests): `runtime/helpers/rewind.rs` (candidate, artifact text byte-equal
  to the inventory's Write artifact, selection, notice bodies, unavailable answers),
  `runtime/methods/workspace_fork.rs` (`checkpoint_after_state`, `matches_checkpoint`,
  `restore_workspace_checkpoint_files` with the D9.3 refusal), `runtime/methods/
  workspace_checkpoint_persistence.rs` (entry id and data, read back). Texts compared instead of
  SHA-256 hashes (zc-core has no SHA-256 dependency; equal texts = equal hashes).
- chat_store.rs (written, compiles in my files): `session_artifact_root(db_path)` (D9.1:
  `<root>/cli/artifacts` for `<root>/cli/db/db.sqlite`, else `artifacts` beside the db),
  `ScreenStore::{artifact_root, list_checkpoints, rewind_status, snapshot_usage}` (D9.2, read
  only), `TurnRecorder::workspace_checkpoint(&result)` (after tool_settled of a Write/Edit),
  `TurnRecorder::rewind(facts, target)` (inside the command's own turn), `refused_file_text`.
  Test `checkpoints_are_taken_listed_and_rewound_as_the_original_with_the_d93_check` written.
  Entry `sequenceNumber` = the session's checkpoint count + 1 (no event log; deviation).

## Brief 9, part 2: checkpoints, rewind, fork -- PINNED, design STOPPED for the coordinator
Nothing of part 2 is built: the design writes outside the scratch area (the user's data directory
and project files), so by the brief it is reported first. Probe `lanes/t2/checkpoint_probe.ts`
(`HOME=$PWD/lanes/t2/scratch/checkpoint-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/checkpoint_probe.ts`; refuses unless HOME, os.homedir() and the workspace are under
lanes/t2/scratch; real bootstrap app, scripted model, real file db; printout masked to
lanes/t2/scratch/checkpoint-out/<stamp>.txt). Verified run: stamp 1796137418613 (89 lines).
Scenario: a.txt "alpha\n", b.txt "beta\n"; turn 1 Read a, Edit a (alpha->ALPHA) + Write made.txt
"one\n"; turn 2 Read b, Write b "BETA\n"; list; bare `/rewind`; `/rewind <Edit a>`; user edits
made.txt then `/rewind <Write made>`; `/rewind checkpoint_nope`; fork from turn 2's checkpoint.
What a checkpoint is (tools.ts `emitFileMutationCheckpoint`, helpers/rewind.ts):
- ONE per successful file-mutation call (output has `filePath`, an array `structuredPatch`, and
  `originalFile` string or null: Write and Edit in the run; any other tool whose output has that
  shape, not checked), taken right after the call; Read and Bash take none. 3 calls -> 3
  checkpoints, 3 artifacts.
- Snapshot = a tool-result artifact FILE `<storage.dir>/cli/artifacts/<session id>/<call id>-
  tool-result-<uuid>.json` (create-app.ts:371; storage.dir = `~/.zcodium` for the real app),
  content type `application/vnd.zcode.workspace-checkpoint+json`, `JSON.stringify(artifact, null,
  2)`: `{createdAt, files:[{afterContent?, afterContentLength?, beforeContent, existedBefore, path,
  structuredPatch}], kind:"workspace_file_before_change", toolCallId, toolName, version:1}`;
  afterContent only when the output has `content` (Write yes, Edit no). Sizes in the run: 598
  (Edit, 6-byte file), 461 (Write new), 660 (Write overwrite). Each holds the WHOLE file before the
  change (and after, for Write). NOTHING deletes them (retention "session" is a label; no pruning
  code in adapters/storage): they grow with every Write/Edit for ever.
- Entry row: `session_entry` id `workspace-checkpoint:<event uuid>`, type
  `runtime/workspace_checkpoint`, data `{eventId, payload:{checkpointId:"checkpoint_<uuid>",
  messageId, targetMessageId (= the turn's USER PROMPT message), toolMessageId (the step's
  assistant message), scope:"workspace", snapshotRef, diffRef (= snapshotRef, the
  `zcode-artifact://<session>/<artifact id>` uri), fileCount:1}, sequenceNumber, traceId, turnId}`.
- `listCheckpoints({limit:50})`: newest first, `{checkpointId, createdAt, diffRef, fileCount,
  messageId, targetMessageId, toolMessageId, preview (the target prompt's text), scope,
  snapshotRef}`. `/rewind` and `/fork` without argument open a selection of these in the TUI
  (selections.ts: "Rewind To Checkpoint", "No workspace checkpoints are available yet.").
What `/rewind <checkpointId>` does (rewind.ts `rewindWorkspaceToCheckpoint`, workspace-fork.ts
`restoreWorkspaceCheckpointFiles`):
- restores ONLY that checkpoint's file: `existedBefore` false or beforeContent null -> the file is
  DELETED (missingOk); else beforeContent is written back (atomic, parents created). No conflict
  check: made.txt edited by the user after the Write was deleted anyway (C5). Later checkpoints of
  the same file are not undone, earlier ones not applied.
- conversation NOT changed (strategy active_chain, reason target_in_active_chain); rows: one
  synthetic user message (semantics kind rewind_notice, source rewind, model-only, hidden) + text
  part "Workspace rewind applied.\nrewindId: rewind_<uuid>\ncheckpointId: <id>\nstrategy:
  active_chain\nrestoredFiles: 1\nrestore <path>\nConversation history was not rewritten by this file
  restore." (`delete <path>` for a deleted file), input_history +1, turn_usage +1, session
  lastOutcome. The `/rewind` text itself is NOT saved as a message. Answers: "Rewound workspace to
  checkpoint <id>: restored 1 file."; bare: "Latest checkpoint: <id> (1 file). Run /rewind latest
  to restore workspace files from it."; unknown: "Checkpoint checkpoint_nope was not found." (no
  message row).
What fork does (`forkFromCheckpoint({targetCheckpointId})`, workspace-checkpoints.ts):
- new session row: task_type fork, parent_id = source, title "Fork of <title>", title_source
  generated, permission {mode}; one `runtime/execution_state` entry (id `<fork id>:runtime-execution-
  state`); copies the source's messages up to and including the target prompt (6 in the run: the
  prompt with contextSnapshot, its agent-listing reminder with `metadata.forkOrigin {sessionId,
  messageId}`, turn 1's 3 assistant messages, turn 2's prompt) with new ids; then a timeline
  assistant message (kind timeline_event, finish completed) and a fork_notice user message
  (metadata `forkContext {kind session_fork, parentSessionId, targetMessageId, targetCheckpointId,
  restoredFileCount}`, text "This session was forked from a previous session checkpoint.\n
  parentSessionId: ...\ncheckpointId: ...\ntargetMessageId: ...\nrestoredSnapshotRef: ...\n
  restoredFiles: 1\nrestore <path>\nContinue from this fork. Do not assume messages after the fork
  point happened in this session."). Rows: message +8, part +15, session +1, session_entry +1.
- AND it restores the checkpoint's file IN THE SAME WORKSPACE (b.txt back to "beta\n"): a fork
  rewrites the user's project files too; no worktree, no copy.
Decisions for the coordinator (before anything is built that writes outside scratch):
- D9.1 Where snapshots go: the original's `~/.zcodium/cli/artifacts/<session>/` (the screen
  already uses the original's data root for the db, decision D1), or another directory.
- D9.2 Disk: the original never deletes them (whole-file copies per Write/Edit). Keep that, or a
  cap (per file size, per session, age).
- D9.3 Rewind and fork overwrite or DELETE project files with no conflict check (the user's later
  edits are lost). Keep the original's behaviour, or refuse when the file's current content is not
  the checkpoint's after state (file-rewind.ts has such a safe/unsafe plan with content hashes for
  its `file_summary_rewind`, not used by `/rewind`).
- D9.4 Fork switches the screen to the new session (the TUI's `forkApp`) while the files of the
  ONE workspace change under the parent session too.
Size of the port (TS lines): rewind.ts 391, rewind-message.ts 740, workspace-checkpoints.ts 357,
session-fork.ts 1498, file-rewind.ts 717, helpers/rewind.ts 324, workspace-checkpoint-persistence.ts
266, stable-fork-boundary.ts 155, workspace-fork.ts 297 = 4,745. The `/rewind` + `/fork` path above
needs from them: candidate + artifact text + notice texts + checkpoint selection (helpers/rewind),
the entry (persistence), list/fork/copy (workspace-checkpoints, session-fork's createForkedSession
and copy), restore (workspace-fork). The conversation rewind, file_summary_rewind, goal and
verifier copies and the stable boundary are not reachable from the original TUI's two commands.
Port pieces available: `zc_adapters::storage::index::NodeToolArtifactStore` (root_dir option), the
Write/Edit outputs carry filePath, structuredPatch, originalFile, content (zc-contracts tools).

## Brief 8 (lanes/t2/BRIEF-8.md) -- STOPPED at a finished piece (context). Calls = R20 4.-7., R21
Built and tested: pieces 1, 2, 3, 5 and part 2's R18b ignored test; R20/R21 written. NOT built:
piece 4 (rewind and fork) and piece 6 (R17b store side). Checks 2026-12-01: fmt-mine clean;
clippy-mine -p polybius 0; mine -p polybius 0 errors 0 warnings (whole build); ./x test -p polybius:
lib 93 (chat_store 24 + 1 ignored), agent_loop 28, approval 23, bash_tool 19, file_tools 3,
home_file 3, tools 3 = 172 passed, 0 failed, 1 ignored.

### Piece 4: rewind and fork -- NOT BUILT (pinned only)
The original's `/rewind <checkpoint>` and `/fork` (bootstrap `listCheckpoints`, `submitPrompt
("/rewind <id>")`, `forkFromCheckpoint`) work on `runtime/workspace_checkpoint` entries and artifact
snapshots (`zcode-artifact://<session>/tool-result-<uuid>`), written after a step whose file tools
changed files (workspace-checkpoint-persistence.ts). Both lists are empty without them, and the
screen writes none. Inventory P10: a workspace rewind is a control turn: input history `prompt`,
a user message + text part (CORRECTED by brief 9's probe: that message is the synthetic
rewind_notice, the `/rewind <id>` text is not saved), lastOutcome, turn_usage; files restored on disk (1); no
messages removed (strategy active_chain, scope workspace). P11: getSession, messages, createSession
(task_type fork, title "Fork of <title>", title_source generated, parent_id), an execution_state
entry, the copied messages up to the target (1 user message + part), a `session_fork` timeline
(assistant + timeline part), a user message + text part; the deleted file restored. Needed first:
the checkpoint entries and the snapshot artifacts (a subsystem of its own). Next run.

### Piece 5: project settings (`local_setting`) -- BUILT, tested
Pinned: inventory rows (mode `{"mode":"build"}`; ruleset `{"version":1,"allow":[{"toolName":"Write",
"ruleContent":"<path>"}]}` from the probe broker's path-scoped suggestion), session-facade.ts setMode
(saves the mode the session ends in, unless group-scoped), create-app.ts:258 (read only when no
start mode is configured), permission-rules-persistence.ts (only addRules; merge with
`applyPermissionUpdates`). Built: `project_mode`, `save_project_mode` (best effort),
`project_rules`, `allow_tool_in_project` (whole-tool row; error = the original's tool failure),
`remove_tool_from_project` (no original counterpart). Test (+1):
`project_settings_are_stored_as_the_original`. Calls: R20 7., R21 (not before the user decides).

### Part 2: R18b test -- WRITTEN (ignored), see REQUESTS R18b status.

### Piece 6: R17b store side -- NOT BUILT (context); unchanged from brief 7.

### Piece 1: session-input ledger of completion notices + `originMeta` -- BUILT, tested
Pinned: inventory run 1796133903946 rows (P3, P13) and the original's code
(background-notifications.ts, steering.ts `discardPersistedPendingSteerInputs`, command-queue.ts);
`lanes/t2/notice_origin_probe.ts` (`./x js lanes/t2/notice_origin_probe.ts`, no HOME, no database:
10 cases of `resolveBackgroundTaskNotificationOriginMeta`). Built:
- chat_tools_exec.rs: `BackgroundTaskNotice` + `origin_meta` (original key order backgroundSource,
  title, workId; `notice_origin_meta`) + `ledger_id`; the queue gives `runtime_command_<n>`
  (`chat_store::next_runtime_command_id`, process-wide counter; every prompt also takes one, as
  turn.ts) and calls the admission hook before the wake; `ExecPorts::set_background_task_notice_admission`.
- chat_store.rs: `admit_background_notice(session, notice)` / `notice_admission(session)` (row
  `{text, taskId, originMeta}`, kind backgroundNotification, delivery queue, admitted; best effort);
  `task_notice` and `reminder("task_notification")` unchanged in signature: they match the
  admitted notices in the body, write the BARE text (the original stores it without
  TASK_NOTIFICATION_PREFIX and prefixes at projection, incoming-message.ts), `originMeta` in message
  and part metadata, anchor `turnId` = the turn that LAUNCHED the task (pinned: offset -3 in the
  inventory = P3's turn, found through the `<tool-use-id>`), then `markSessionInputPromoted`;
  `load` sweeps admitted rows to discarded/session_resumed; restore re-prefixes notice texts.
- Finding (original's defect, reproduced): `runtime_command_<n>` restarts at 1 per process and
  session_input's key is `id` alone: in a second run the first notice's `on conflict(id)` rewrites
  an OLD row's kind/payload and keeps its session and status, so the new admission is lost and its
  promotion matches nothing. Kept as the original; a fix would be a deviation (coordinator).
- NOT built: the `sendText` ledger rows of queued/steered prompts (`pending_turn_<id>_<n>`; the
  screen's queue is lane t3's, R20 4.).

### Piece 2: the generated title -- BUILT, tested
Pinned: `lanes/t2/title_clean_probe.ts` (`./x js lanes/t2/title_clean_probe.ts`; cuts the private
functions out of title-generation-sidecar.ts and runs them through Bun's transpiler: 35
cleanGeneratedTitle cases, 5 normalizeTitleInput, 4 guard cases), the prompt's UTF-16 length 997 and
FNV-1a 6c377100 (notice_origin_probe.ts), inventory P1 rows (title row, `session_title` usage row).
When: the first prompt of a NEW session (resume.ts sets turnNumber to the user-message count, so a
reopened session never asks), right after the prompt is saved, beside the turn (turn.ts:758),
normalised input >= 10 code points. Model: the session's, lowest reasoning level, max output
min(5000, model max), no tools, 60 s. Failure: logged only; the first-input title stays.
Built: `normalize_title_input`, `should_generate_title`, `clean_generated_title` (zc_regex JsRegex),
`title_messages`, `SESSION_TITLE_SYSTEM_PROMPT`, `TurnRecorder::take_title_seed`,
`ScreenStore::generate_session_title(seed, ask)` (ask = the screen's model call, returns
`TitleAnswer {text, finish_reason, tool_calls, usage}`; writes the usage row either way; guarded
update with expectedTitleSources default/first_input/generated + titleMessageID; skips child,
custom, first-query-edited), `set_custom_title` (setCustomSessionTitle).
Tests (chat_store 16 -> 22, +6): `background_notices_go_through_the_session_input_ledger_as_the_original`,
`a_batch_and_a_mid_turn_notice_are_promoted_with_their_message`,
`the_batch_origin_is_resolved_as_the_original` (10 cases), `the_title_functions_answer_as_the_original`
(35+5+4 cases + prompt hash), `a_generated_title_replaces_the_first_input_title_as_the_original`,
`a_title_request_that_fails_or_answers_nothing_keeps_the_title`. Changed:
`follow_ups_notices_and_reminders_are_written_as_the_original` (restored notice bodies carry the
prefix again). Checks: clippy-mine 0, chat_store 22/22.
Deviations: title usage row `variant` null (no reasoning level on the screen's endpoint), rawUsage in
the port's usage shape (as main_turn rows).

### Piece 3: the subagent child session -- BUILT, tested
Pinned: inventory P4 rows (child row: task_type subagent_child, parent_id, title = first input
"Look.", first_input, permission {mode}, trace_id = the PARENT's trace id, last_outcome; 3 entries;
messages timeline_event, user_prompt, assistant_response all with agent `zcode-<agentType>`
(subagent.ts:310); usage row query_source `subagent`, task_type subagent_child, id
`usage_model_subagent_<assistant msg>_0`; 1 turn_usage row, 0 tool rows); runner.ts:811 child id =
`createSessionId("subagent_" + agentId)` (the agent id alone finds the child after a restart; the
parent's Agent row holds only `agentId: agent_<uuid>` in its output); subagent.ts:463-483 +
timeline-persistence.ts: a NEW child (or a resumed one whose model changed) gets a model-change
separator before its first prompt (message id `msg_<part id>_message`, its own parentID; part
`part_<part id>_timeline`, toModel only).
Built: `ScreenStore::child_session_id(agent_id)`, `begin_child_session(child facts, parent id, agent
name, prompt)` (row + entries + separator; nothing again for an existing child),
`begin_turn(child id)` records the child's turns (agent, `subagent`, `subagent_child`: the recorder
carries a `SessionRole`), `child_sessions(parent)`, `load_child(parent, agent_id)` (checks the
parent link; registers the child so its next turns are the child's). `to_part` accepts timeline
parts; restore skips timeline-only messages (providerVisibility hidden).
Test (+1, chat_store 23): `a_subagent_child_session_is_written_and_found_again_as_the_original`
(row, entries, message kinds and agents, separator message and part content equal to the
original's, usage rows, listing, reopened child, wrong parent refused, resumed child without a
second separator). Checks: fmt-mine clean, clippy-mine 0, chat_store 23/23.
Not built: a resumed child whose model changed gets no `fromModel` separator (the screen's child
always runs the parent's model); `notifySessionReady`/SubagentSpawned events (no event log).

## Brief 7, part 1: the inventory (probe `lanes/t2/db_inventory_probe.ts`) -- done
Run: `HOME=$PWD/lanes/t2/scratch/inventory-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/db_inventory_probe.ts` (refuses unless HOME and os.homedir() are under lanes/t2/scratch;
the real bootstrap app through `createRegistryBackedTestApp`, scripted model, title generation ON
as the TUI (`TUI_TITLE_GENERATION_CONFIG = {}`), the TUI's own input path `app.sendInput`, a REAL
FILE database `lanes/t2/scratch/inventory/<stamp>/db/db.sqlite` opened with
`SqliteSessionStore.openStartup` behind a proxy that logs every store call per phase; the printout
goes to `lanes/t2/scratch/inventory-out/<stamp>.txt`, masked). Verified run: stamp 1796133903946;
the scratch HOME has no `~/.zcodium` before or after. Phases: P1 turn with TodoWrite, Read, Write
(answered "always allow in this project"), Bash; P2 `setMode(plan)`, a turn, back to build; P3 a
background Bash and its idle notice turn; P4 a foreground Agent; P5 Escape mid-tool; P6 steer +
queued input during a turn; P7 slash-command history + Up recall; P8 `/goal` (setTarget, paused,
clear); P9 custom title; P10 `/rewind <checkpoint>`; P11 `/fork` (forkFromCheckpoint); P12 `/new`
(a second app, new session); P13 resume of A in a new app; P14 soft delete of the second session.
Final row counts: session 4, message 37, part 70, todo 1, session_entry 11, model_usage 19,
tool_usage 7, turn_usage 11, input_history 12, session_input 3, local_setting 2, schema_migration 24;
every other table 0 (session_target was 1 between setTarget and clearTarget).
Probe limits: P5's abort through `sendInput({abortSignal})` did NOT cancel the Bash call in this
harness (the call completed after 3 s); the Escape rows stay the ones pinned at runtime level by
`session_cases_probe.ts` (Brief 4). P6's steer and queued input were not drained (the TUI drains its
queue itself, `completeExternalQueueDrain`), so they stayed `queued` until P13's resume discarded
them.

| table | written by the original (code, when) | read by | screen today |
|---|---|---|---|
| schema_migration | migration runner at every open (24 ids) | runner | W+R (ported runner) |
| session | core events.ts `persistSession` at the first prompt; `updateSession` lastOutcome+timeUpdated at every turn end; title: session-title.ts (first_input at creation, generated by the title sidecar after the first prompt, custom by `setCustomSessionTitle`); fork: session-fork.ts (task_type fork, title "Fork of <title>", parent_id); subagent child (task_type subagent_child, parent_id, title = first input of the child prompt); soft delete: `softDeleteSession` only from the protocol server's deleteSession (`zcode agent-server`/`app-server`), not the TUI | resume, `/resume` list, `--continue`, fork, rewind | W+R (first_input title, lastOutcome); no generated/custom title, no fork, no child, no delete |
| message, part | core message-persistence (prompt, steps, tools, reminders, notices), rewind (a user row for `/rewind`), fork (copied rows + a `timeline` part), goal (user rows for set/pause/clear), child session (own rows) | resume, rewind, fork, transcript | W+R (prompt, steps, tools, reminders, notices, agent listing); no rewind/fork/goal/child rows |
| todo | TodoWrite handler `updateTodos` | todo reminder (`readTodos` each turn), resume | W+R |
| session_entry | `runtime/model_selection` (session-facade at creation + model switch), `runtime/bash_shell_selection` (bash-shell-snapshot.ts at creation), `runtime/execution_state` (creation + every setMode), `runtime/workspace_checkpoint` (workspace-checkpoint-persistence.ts after a step whose file tools changed files), fork copies, dynamic-workflow activation | resume (5 `sessionEntries` reads), `/rewind` and `/fork` lists (checkpoints) | W+R model_selection, execution_state; not bash_shell_selection, workspace_checkpoint |
| model_usage | usage-observability.ts `recordModelUsage` per model request (main_turn, session_title, goal_summary_title, child) | protocol server only (queryAppUsage/queryTaskUsage); the TUI reads none | none |
| tool_usage | usage-observability.ts / turn-tool-usage.ts `upsertToolUsage` at running, completed, error (one row per call, upserted) | protocol server only | none |
| turn_usage | usage-observability.ts `upsertTurnUsage` at every turn end (also `/rewind`'s control turn) | protocol server only | none |
| input_history | input-facade.ts: `prompt` (a started turn), `steered_input` (a queued input), `slash_command` (command-center history.ts) | Up/Down recall `recallPreviousInputHistory` (per project, newest first) | none (Up/Down in memory) |
| session_input | core events.ts ledger: `sendText` at TurnSteerQueued (steer/queue), `backgroundNotification` at a notice's admission (then `markSessionInputPromoted` with the message id); resume settles leftovers `discarded`/`session_resumed` | resume (`listSessionInputs`) | none |
| local_setting | session-facade setMode -> `saveProjectPermissionMode` (namespace permission, key mode); "always allow in this project" -> `saveProjectPermission` (namespace permission, key ruleset) | app start `getProjectPermissionMode` (the project's default mode); every tool call `getProjectPermission` | none (the user's order: the project rule is not saved; the mode default is not read) |
| permission | NOTHING writes it (legacy table; `getProjectPermission` falls back to it when local_setting has no ruleset) | legacy fallback read | none |
| session_target | `/goal` (setTarget, updateTargetStatus, clearTarget deletes), goal runs (start/heartbeat/finish), `updateTargetSummaryTitle` (goal_summary_title request) | `readTarget` before every turn and in resume | none |
| dwf_run, dwf_node, dwf_event, dwf_actor | dynamic workflows (`/dwf`, CreateWorkflow; bootstrap dynamic-workflow-run-*); `workflowJournalStore()` opened at app start, no rows without a workflow | workflow status/replay | none (no workflow feature) |
| workflow_run, workflow_event, workflow_activity, workflow_definition, session_task_link | script workflows (`/workflow`, bootstrap script-workflow-*) | workflow status | none (no workflow feature) |
| zcode_database_identity | NOTHING writes it (created empty by the shared legacy migration; read with `WHERE 0`) | none | none |
| sqlite_sequence | SQLite's own (no AUTOINCREMENT table had rows) | SQLite | n/a |

## Brief 7, part 2: PARTLY BUILT (STOPPED at a finished piece: context). Calls = R20
Second probe `lanes/t2/db_path_config_probe.ts` (`HOME=$PWD/lanes/t2/scratch/dbpath-home ./x js
lanes/t2/db_path_config_probe.ts`; 21 cases of getSessionDbPath(createConfig({env,
workingDirectory}))): env over project files over the user file; a ZCODE_ variable set but EMPTY
gives the default even when a file names a path; "", a number, bad JSON or a `//` comment in a file
count as not set; project files = `zcode.json` then `.zcode/config.json` in each directory from the
nearest `.git` above the working directory down to it (last wins); relative paths and a bare `~`
resolve against the process cwd, `~/x` against home.
Built in crates/polybius/src/chat_store.rs (module text lists every deviation):
- usage tables: `TurnRecorder::set_tool_metadata`, `tool_permission(call, ToolPermissionStep)`,
  `model_request_ended(finish, usage, &UsageEnd)` (falls back to `step_finished` / `turn_ended`),
  tool rows upserted at pending (scheduled), permission steps, settle (event + result writers, the
  store's merge gives the final row), model row per step, turn row after the session update;
  best effort (a failed usage write never stops saving).
- input history: `ScreenStore::record_input_history(dir, session, text, kind)` and
  `recall_previous_input_history(dir, skip)` (per project, newest first, survives a restart).
- `runtime/bash_shell_selection` entry at session creation, between model selection and execution
  state (`open` resolves the shell with `resolve_effective_bash_shell_selection`;
  `set_shell_selection` overrides).
- `session_db_path` reads the user and project config files with the pinned precedence (same
  signature: chat.rs needs no change).
- soft delete: `ScreenStore::delete_session(id)`.
- one trace id per session and run (session row and usage rows share it, as the original's app).
Tests (chat_store 11 -> 16, +5): `the_usage_tables_are_written_as_the_original` (2 tool rows incl.
a permission ask and an error, 2 model rows, turn row; Escape mid-stream: cancelled request and
turn), `the_input_history_survives_a_restart_and_recalls_newest_first`,
`a_new_session_writes_the_shell_selection_entry_between_the_others`,
`the_config_files_place_the_database_as_the_original` (18 of the probe's cases),
`a_deleted_session_is_neither_listed_nor_reopened`. Changed: `a_turn_is_written_in_the_original_rows`
leaves the shell entry to its own test. Found by the tests: an error row has no exit code and 0
output bytes (as the original's error row of probe run 1796133815156), absent token counts are 0
in the store (its integer default), the id keys are `assistantMessageID` / `parentUserMessageID` /
`userMessageID`.
Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius` none (2 fixed); `mine -p polybius`
0 errors 0 warnings (whole build); `./x test -p polybius`: lib 85, agent_loop 24, approval 23,
bash_tool 19, file_tools 3, home_file 3, tools 3 = 160 passed, 0 failed; chat_store 3 repeated
runs 16/16, 0.75-0.76 s.
NOT built (left for the next run of this brief, in this order): the session-input ledger of
background notices + `originMeta` on the notice rows (pinned: ledger row id `runtime_command_<n>`,
kind backgroundNotification, delivery queue, payload {text, taskId, originMeta {backgroundSource
"bash", title, workId}}, status promoted with the message id; resume settles leftovers
discarded/session_resumed); the generated title (pinned: SESSION_TITLE_SYSTEM_PROMPT request after
the first prompt, input >= 10 chars, updateSession with expectedTitleSources; cleanGeneratedTitle
not yet pinned case by case); the subagent child session (pinned in the inventory: task_type
subagent_child, parent_id, title = first input, its own 3 entries); rewind and fork rows; the
project mode preference in local_setting (a coordinator decision: it changes the start mode); the
ignored byte-order test of R18b; nothing of this is called by the screen yet (R20).

## R-AGENT-2 in the store (coordinator 05:30) -- BUILT and tested (STOP: report). Calls = R15b
Probe `lanes/t2/agent_listing_probe.ts` (run: `HOME=$PWD/lanes/t2/scratch/sessions-probe/home
./x js lanes/t2/agent_listing_probe.ts`; original AgentRuntime, in-memory SQLite store, one
session, four runtimes: A first turn, B resumed same types, C resumed + profile `reviewer`, D
resumed without it; V and X tool states). Facts:
- The listing is its OWN synthetic user message (not a part of the prompt): semantics kind
  `system_reminder`, source `agent_listing_delta`, origin agent_runtime, ui/transcript hidden,
  provider visible, model-only, message metadata `{source, visibility}`, anchor `{turnId,
  origin: synthetic}`; one text part (synthetic, time start=end) with metadata
  `{runtimeMessage: {source, agentListingDelta: {addedTypes, addedLines, removedTypes, isInitial,
  showConcurrencyNote}}, source, visibility}`. Row order: prompt, listing, assistant (parent =
  prompt, orderedMessageIds = [prompt, listing, assistant]).
- Request order: the listing goes IN FRONT OF its round's prompt (A req0 listing, req1 prompt),
  live and after a resume (C req5 delta, req6 prompt).
- "Already listed" is RESTORED from the rows (the hydrator reads `runtimeMessage.
  agentListingDelta`, `parseAgentListingDelta`): B (same types) sends no listing and writes no
  listing row; C sends and stores only `New agent types are now available for the Agent tool:\n-
  reviewer: Reviews a diff. (Tools: Read)` (isInitial false); D the removal + ambient note.
- V (TaskOutput `task_id: ""`): tool row error `Task ID is required`, state metadata
  `{modelContent: "<tool_use_error>Task ID is required</tool_use_error>"}`, part metadata {}.
- X (Escape during Bash `sleep 3`, Write second in the step): Bash error `Bash was cancelled and
  the child process was asked to stop`; Write (never started) error `Tool execution cancelled`,
  state metadata {}; the file was not written.
Built in crates/polybius/src/chat_store.rs: `TurnRecorder::agent_listing(facts, &delta, body)`
(row shape above), `LoadedSession::agent_listing: Vec<AgentListingDelta>` (restored in saved
order, malformed deltas dropped as the hydrator drops them), module text updated.
Tests (+2, chat_store now 11): `the_agent_listing_is_written_and_reopened_as_the_original` (3
turns A/C/D through the screen's own collector with the embedded-search branch on: bodies equal
to the probe's, message rows 1/4/7 and part rows 1/6/11 equal, parent + ordered ids; reopened
deltas equal; the collector over them: B none, C reviewer, D removal, all none; reminder kept in
the reply; malformed delta dropped, text kept) and
`a_validation_failure_and_a_call_cancelled_before_it_started_are_written_as_the_original` (V
through the screen's own ChatTools result, X through `failed_execution`; rows equal to the
probe's). Both passed on their first run.
Checks: `fmt-mine` clean; `clippy-mine -p polybius` none; `mine -p polybius` 0 errors 0 warnings
(whole build, lane t3's in-progress files included); polybius lib 80, agent_loop 18, approval 23,
bash_tool 19, file_tools 3, home_file 3, tools 3, 0 failed; chat_store 5 repeated runs 11/11,
0.46-0.47 s.
Not verified: the screen's calls (R15b, lane t3); the listing's order relative to a
`todo_reminder` row in the same turn (not probed).

## Brief 5, part 1: the original pinned (probe `lanes/t2/agent_task_probe.ts`) -- done
Run: `HOME=$PWD/lanes/t2/scratch/agent-task-home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t2/agent_task_probe.ts` (the real bootstrap app, scripted model, scratch HOME; ids, dates,
HOME and durations normalized in the printout). Facts:
- Registry entry of a `run_in_background` agent. Running: taskId = agentId, agentType,
  childSessionId `sess_subagent_<id>`, description, isBackgrounded true, outputFile
  `<storage>/cli/agents/<parent session>/<id>/output.txt`, parentToolCallId, parentSessionId,
  prompt, startedAt, status running, taskType + type local_agent, traceContext, turnId,
  branchGeneration 0, messageSink. Completed: messageSink dropped (`withoutRuntimeMessageState`),
  + completedAt, output (the AgentOutput completed record), usage {durationMs, modelUsage,
  toolUseCount, totalTokens}, notified true. Failed: + completedAt, error, usage {durationMs},
  notified true. Stopped (TaskStop): status killed, error "Background agent task stopped.",
  usage {durationMs}, notified true. `notified` is set when the notice is queued, at the end.
- Notices (each a `<system-reminder>` with the notification prefix; mid-turn after the tool
  results, idle as a new turn): completed `<task-id>/<tool-use-id>call_bg/<output-file>/
  <status>completed/<summary>Agent general-purpose task &quot;Look around&quot; completed./
  <result>` (text XML-escaped) `/<usage><subagent_tokens>7</subagent_tokens><tool_uses>0
  </tool_uses><duration_ms>N</duration_ms></usage>`; failed: summary `... failed. child model
  failed`, `<error>child model failed</error>`, `<usage><duration_ms>N</duration_ms></usage>`;
  stopped: summary `... stopped.`, usage duration only, no result, no error.
- TaskOutput, running: block false `not_ready` and block true (timeout 300) `timeout`, both
  with task_id, task_type local_agent, status running and no output block. Ended: block false
  and block true `success`, status completed, `<output>` = the agent's text unescaped. Stopped:
  `success`, status killed, `<output>Background agent task stopped.</output>` (read from the
  output file the runner writes) and `<error>Background agent task stopped.</error>`.
- A notice FOLLOWS a TaskOutput read of a finished agent task (E1: read after the end; E2: a
  block-true read that waited through the end): the notice is queued at the end, before any
  read, and the read's `notified` mark does not take it back.
- TaskStop on a running background agent: `{"message":"Successfully stopped task: <id> (Stop
  me)","task_id":"<id>","task_type":"local_agent","command":"Stop me"}`; the registry entry is
  killed, the child's model call is aborted with `Error: Background agent task stopped.: <id>`,
  the stopped notice follows the TaskStop result mid-turn; a second TaskStop: `Task <id> is not
  running (status: killed)`; no second notice from the aborted child (terminal check).
- Sealed (S1 with a control S1x where the seal is a no-op): when a child's turn ends the
  runner calls `sealBackgroundTaskNotifications({reason: subagent_terminal | subagent_cancelled})`
  on the child runtime. Sealed, a child's background Bash that ends later queues nothing (the
  tracker's `shouldEnqueueBackgroundTaskNotification` says no; queued ones are dropped when
  drained): S1 enqueued [] and the child made 2 model calls. Unsealed (S1x) the child runtime
  queued `child:Bash` and ran a third model call with the notice (an idle notice turn of an ended
  child). Only Bash (tool name Bash or registry type local_bash) is sealed; a cancelled child
  also stops its running background Bash tasks (`cancelRunningRuntimeBackgroundTasks`).

## Brief 5, part 2: lane t2's side BUILT and tested (STOP: report). The calls are R19 (lane t3)
- crates/polybius/src/chat_tools_exec.rs: trait `SubagentTaskStop` (`stopTask`), registered with
  `ExecPorts::set_subagent_task_stop`; `ExecPorts::enqueue_task_notification(task_id, text)`
  (`enqueueBackgroundNotification`: registry claim, title = trimmed description or id),
  `complete_background_agent(id, &AgentOutput)`, `fail_background_agent(id, error)`,
  `stop_background_agent(id, abort)` (the runner's finalize functions: output files
  `output.txt` + `task.output`, registry entry, notice once), `seal_background_task_notifications
  (NoticeSealReason)`; `format_local_agent_task_notification` + `LocalAgentTaskNotificationInput`
  + `LocalAgentNoticeStatus` (copy of completion-notification.ts, lane t3's skeleton);
  `BACKGROUND_AGENT_STOPPED_MESSAGE`, `background_agent_stopped_reason(id)`;
  `BackgroundTaskNotice.tool_name`; `BackgroundControl` gained `task_registry`, `queue_notice`,
  `seal_background_task_notifications`, `set_subagent_task_stop`. TaskStop's control routes
  `local_agent` to the registered stop (none: "cannot be stopped"; `None`: not found, lost).
  `cancel_background_tasks` claims and stops running background agents through the stop (commands
  first in the returned ids; foreground agents untouched; a command claim only when the adapter
  exists). The tracker's `should_enqueue_background_task_notification` and the notice drain apply
  the seal (`should_suppress_sealed_subagent_bash_notification`, zc-core).
- Tests (bash_tool.rs, +2): `background_agents_notify_and_answer_task_output_and_task_stop_as_the_
  original` (stand-in subagent port; E1 running not_ready/timeout, completed entry, ended reads
  block false/true, notice after the reads, once; E2 block-true read through the end + notice; F
  failed entry, output file, idle batch; G TaskStop text, stop routed, token reason, killed entry,
  stopped notice, no second notice, second TaskStop, TaskOutput on killed; Escape: background
  agent stopped through the stop, no notice, foreground left running) and
  `a_sealed_child_queues_no_notice_for_its_background_commands` (unsealed control delivers;
  queued-then-sealed dropped; sealed before the end: nothing queued, entry `notified: false`;
  every process group gone from /proc within 4 s). Found by the second test: the tracker
  registers a command with `notified: false`, not absent (my expectation, corrected).
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius` none (3 clone-on-copy findings
  fixed); `mine -p polybius` whole build 0 errors 0 warnings; tests: zc-core 176 passed 0 failed;
  polybius lib 75 passed 2 FAILED (lane t3's in-progress chat_view.rs: its command panel tests
  miss `/quit`, not lane t2's code), agent_loop 10, approval 23, bash_tool 19, file_tools 3,
  home_file 3, tools 3, 0 failed; bash_tool 5 repeated runs 19/19 each, 1.97-1.98 s.
- Deviations (module text): the end of an agent task is one atomic registry step (update +
  claim; the original relies on one event loop and has a race between its artifact write and
  update); a stop of a task the screen's Escape/exit claimed commits without a notice (the
  original would roll it back and throw; it never claims a running agent); output-file write
  errors ignored, `metadata.json` not written; no session events, no logger; the seal is not
  checked against a child flag (the caller seals only a child's ports; ZCodium ignores a seal on
  a main runtime); `subagentBackgroundBashMaxMs` (1 h cap of a child's background Bash) still not
  ported (tracker module text).
- NOT verified: anything on the screen (R19 not made); a real child thread racing a stop (the
  atomic end is tested only sequentially and with one completing thread); TaskOutput of a FAILED
  agent (not printed by the probe, not asserted).
- R-AGENT-2 (lane t3's request, saved listing deltas): answered in REQUESTS.md, not done.

## Brief 4, stage 1: BUILT and tested (STOP: report). The screen's calls are R15 (lane t3).
- crates/polybius/src/chat_store.rs (whole file, lane t2): `session_db_path(vars, home, cwd)`,
  `ScreenStore::{open, path, saving, take_notice, list_sessions, latest_session, load,
  session_port, set_execution_state, set_model, begin_turn}`, `SessionFacts`, `TurnRecorder::
  {user_prompt, follow_up, task_notice, reminder, step_started, reasoning, text, tool_pending,
  tool_running, tool_settled, step_finished, turn_ended}`, `StepUsage`, `TurnOutcome`,
  `LoadedSession`, `RestoredItem/RestoredReply/RestoredPart/RestoredTool/RestoredToolState`,
  `ResumeCounts`, texts `format_resume_result`, `format_new_session_result`,
  `session_list_text` (+ `session_selection_items`, `short_id`, `format_time`), constants
  `ZCODIUM_CLI_VERSION` "0.17.0", `SCREEN_PROVIDER_ID` "polybius-endpoint",
  `RESUME_CONTINUE_CONFLICT`, `no_resumable_session`, `open_failed_notice`,
  `saving_stopped_notice`. R16 copies inside, each named with its TS file in the module text.
- Tests (chat_store.rs, 9; scratch databases beside the test executable, home and cwd
  injected, never the real root): data root (8 cases), a full turn vs the probe's rows
  (3 messages, 10 parts, session columns, 2 entries, todo), pending/running states,
  Escape mid-stream / mid-tool / endpoint failure, todo reminder + follow-up + mid and idle
  notices + parents + completion anchors, refused calls (denied, invalid input, unknown tool),
  reopen (counts 3/3, 10 parts, mode, model, todos, items, list, latest, not found, no second
  row), D3 (open failure, one notice, todos kept in memory), texts.
- Found and fixed by the tests: the model-selection entry carries the bare selection (the
  storage adapter wraps it in `{ modelSelection }`, as the original's); written double-wrapped
  first.
- Found, not mine (R18): user message and tool part rows have the same content as the
  original's but another key order (struct-field order); tests compare rows by content.
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine -p polybius`: no findings; `mine -p
  polybius`: 0 errors 0 warnings (whole build); `./x test -p polybius`: unit 74 (chat_store 9)
  + agent_loop 7 + approval 22 + bash_tool 17 + file_tools 3 + home_file 3 + tools 3, 0
  failed; chat_store 5 repeated runs: 9/9 each, 0.36-0.37 s.
- Deviations (also in the module text): store open failure or a failed write -> one notice,
  unsaved run (D3); not written: usage tables, generated title, shell-environment entry,
  session-input ledger (follow-up `sourceCommandId`, `markSessionInputPromoted`), notices'
  `originMeta`; completed tool metadata = `{ schemaVersion: 1 }` (R17: no read-file state, no
  display: after a reopen an Edit needs a fresh Read, Write/Edit rows have no diff box); user
  config file key `storage.sessionDbPath` not read; bare `/resume` = notice list (D4); part
  order within a step follows the screen's events (the original's streaming coordinator
  writes an early read-only tool before the reasoning part).
- NOT verified: anything on the screen (R15 not made yet); `validate_input` and
  cancel-before-start tool states (not pinned); the anchor of a notice that carries a turn id
  (pinned with an empty trace context); a real ZCodium reading these rows (no ZCodium
  installation here; D1 shares its file).
- Scratch: 80 files under target/t2/.../out/chat_store_scratch after 8 test runs (no rm).

## Brief 4, stage 1 build (coordinator 04:20: design accepted; D1 original root, D2 pin,
## D3 notice + unsaved, D4 notice list, D5 pin, D6 /new + /clear, R16 copies in chat_store.rs)
Second probe `lanes/t2/session_cases_probe.ts [case]` (same HOME rule), results:
- escape_stream (abortSignal mid-text): reasoning + text parts saved with what streamed, NO
  step-finish, assistant saved completed with no finish and error `{ name: "Error", data: {
  message: "Turn was cancelled.", code: "TURN_CANCELLED", attribution: { providerErrorCode:
  "20", retryable: false }, turnResult: "cancelled" } }`; session last_outcome "interrupted".
- escape_tool (Bash sleep, abort 400 ms): tool pending, running, error "Bash was cancelled and
  the child process was asked to stop" (metadata {}), step-finish tool-calls, assistant
  completed finish tool-calls, no error; last_outcome "interrupted".
- plan (planEnabled): NO reminder row (runtime_mode and plan_mode_exit stay in memory only,
  turn-loop.ts commitTurnRequestEntries); entry execution_state {mode, planEnabled: true}.
- continuation (finish "length"): NO continuation message; next step = next assistant
  message (parent = the prompt).
- follow_up (steer guide): a real user prompt message with metadata { turnSteerDelivery:
  "guide" }, written after the step's assistant completed; the next assistant's parentID is it.
- task notices (persistBackgroundTaskNotificationBatch): user message kind
  background_notification, source "background_task", synthetic, visibility model-only, anchor
  origin backgroundResult, metadata { inputPresentation: "task_notification" (idle) or
  "task_notification_steer" (mid-turn), originMeta?, visibility, source }; part text = bodies
  joined by a blank line, metadata { inputPresentation, originMeta?, visibility,
  runtimeMessage: { source: "legacy_synthetic" }, source }.
- refused: denied Write -> error "<denial message>" metadata {}; invalid TodoWrite -> error
  "Tool input failed inputSchema validation", metadata.modelContent "<tool_use_error>..."; unknown
  tool -> error "Tool not found: NoSuchTool". All parts pending at arrival, running, then error.
- D2: a user-defined provider's id is the user's own key (legacy CLI config importer: "my-llama"
  -> providerId "my-llama"; the desktop service seeds "new-provider"): no fixed id ->
  `polybius-endpoint`. D5: version = apps/zcode-cli/package.json "0.17.0" (build.mjs
  readRootPackageVersion -> __CLI_VERSION__ -> createApp version -> session.version).

### Pinned on the original
Probe `lanes/t2/session_rows_probe.ts` (run: `HOME=$PWD/lanes/t2/scratch/sessions-probe/home
./x js lanes/t2/session_rows_probe.ts`; refuses to run unless HOME is inside that scratch
directory; store = ":memory:"; ids and the scratch path are masked in its output). A real
`AgentRuntime` (core/tests createTestAgentRuntime, streaming model, mode build, node file system
adapter, title generation off) runs 3 turns: T1 = reasoning + text + TodoWrite + Read, then
"Done."; T2 = 10 Read steps then text (fires the TodoWrite reminder); T3 after
`resumeFromStore` on a new runtime. Store write calls are logged in order.
- Data root: `getSessionDbPath(createConfig({ env }))` (bootstrap/src/app/session-store.ts):
  default `~/.zcodium/cli/db/db.sqlite` (also `getDefaultSessionDbPath`), env
  `ZCODE_SESSION_DB_PATH` or `ZCODE_SESSION_DB` (env-config.adapter.ts, prefix `ZCODE_`; with
  both set the one later in the env object won: `rel/d.sqlite`), `~/x` -> home, a relative path
  -> process cwd (with an explicit workingDirectory: that directory). User config file
  `~/.zcodium/cli/config.json` key `storage.sessionDbPath` also sets it (read, not run).
  Migrations write table backups under `<root>/backup` (`<root>` = the directory above
  `cli/db/`; ported migration_runner.rs).
- Tables written by T1 (row counts): session 1, session_entry 2, message 4, part 11, todo 1,
  model_usage 2, tool_usage 2, turn_usage 1 (schema_migration 24 before any turn).
- Write order of T1 (store calls): createSession; saveSessionEntry runtime/model_selection;
  saveSessionEntry runtime/execution_state; saveMessage(user prompt) + savePart(text);
  saveMessage(user, synthetic reminder) + savePart(text) [the agent listing; the screen's lead
  reminders take this place]; per step: saveMessage(assistant, no `completed`) ; savePart
  step-start; savePart tool `pending` (as the call arrives) ; savePart reasoning (at its end,
  time start/end) ; savePart text (at its end) ; savePart tool `running` ; updateTodos (inside
  TodoWrite's handler) ; savePart tool `completed` ; savePart step-finish ; saveMessage(assistant
  with completed, finish, tokens). Turn end: saveMessage(last assistant again), updateSession
  `{ id, lastOutcome: "completed", timeUpdated }`, upsertTurnUsage. Usage rows interleave
  (upsertToolUsage per tool state, recordModelUsage per step).
- Session row (lazy: written at the FIRST prompt, not at start; core runtime/methods/events.ts
  `ensureSessionPersisted`/`persistSession`): id `sess_<uuid v4>` (the screen's format already),
  projectID `proj_` + slugify(directory)[..80] (`projectIdFromDirectory`), slug =
  slugify(id) (= the id), directory = path = the start directory, title = titleFromInput(prompt)
  (whitespace runs -> one space, trimmed, > 60 chars -> first 57 + "..."; empty -> "Untitled
  session"), titleSource "first_input", traceID, version, permission `{ "mode": <mode> }`,
  task_type "interactive"; time_title_updated set; last_outcome after each turn.
- Session entries: id `<session id>:runtime-model-selection` type `runtime/model_selection` data
  `{ modelSelection: { providerId, modelId } }`; id `<session id>:runtime-execution-state` type
  `runtime/execution_state` data `{ mode, planEnabled }` (rewritten by
  applyRuntimeExecutionState on each mode/plan change, only once the session row exists; the
  model entry by persistRuntimeModelSelection on a model switch).
- User prompt message data: role user, time.created, agent "zcode-agent", modelSelection,
  contextSnapshot.envInfo, semantics { origin real_user, kind user_prompt, ui/provider/transcript
  visible }, anchor { turnId, origin realUser }, tools { <name>: true ... }, model { providerID,
  modelID } (added by the codec); part: text = the prompt UNTRIMMED, time start = end.
- Reminder message (persistRuntimeReminderMessage): role user, synthetic, visibility
  model-only, metadata { source, visibility }, semantics { origin agent_runtime, kind =
  the source ("todo_reminder"), source, ui hidden, provider visible, transcript hidden }, anchor
  origin synthetic; part text = the body (no tags), synthetic, metadata { runtimeMessage: {
  source }, source, visibility model-only }.
- Assistant message per STEP: parentID = the prompt's message id, modelId, providerId, mode,
  planEnabled, agent, path { cwd: current (moves with Bash cd), root: start }, cost 0, tokens {
  input, output, reasoning, cache { read, write } }, finish, semantics assistant_response.
  Parts: step-start; reasoning { text, time }; text { text, time }; tool { callID,
  declarationIndex, tool, metadata {}, state }; step-finish { reason, cost 0, tokens }.
- Tool state (tool-result-settlement.ts settleToolResults): completed { input, output =
  stringifyToolResultOutput (the model's text), title = tool name, metadata { schemaVersion 1,
  serialization {...}, readFileState {...} (Read), display (when the result has one) }, time };
  error { input, error = result.error.message ?? content, metadata { modelContent (when a
  string) }, time }.
- Todos: table `todo` (session_id, content, status, priority, position, times) via
  updateTodos from TodoWrite's handler (the port's `update_todos`).
- Ids: message `msg_<8 base36 time>_<uuid>`, part `part_<8 base36 time>_<uuid>`.
- listSessions({ directory, limit, roots: true }) matches the directory exactly (a subdirectory
  lists nothing).
- Resume (`resumeFromStore`): "Session not found: <id>" when absent or soft-deleted; result {
  appliedMessageCount 17, messageCount 17, partCount 46, interruptedToolCount 0, directory,
  readFileStateRestoredCount 11, ... }. The resumed request replays the saved rows: the
  persisted reminders (agent listing, todo_reminder) come back in place; NOT the same as the
  live history: the live "You have called Read with the same..." reminder is not saved (absent
  after resume), and every resumed assistant message carries `toolCalls: []`.
- Options (cli/src/arguments.ts, resume.ts, run.ts): `--resume <id>`, `--continue` / `-c`
  (latest root session of the cwd: listSessions limit 1), both: "--resume and --continue cannot
  be used together.", none: "No resumable session found for <cwd>" (an Error at start).
- Slash commands (cli/src/command-center/slash-commands.ts, create.ts, formatters.ts,
  selections.ts, utils.ts; all zc-cli skeletons): `/resume` bare = selection "Resume Session"
  (prompt "Choose a session to resume.", help "Type to filter, Up/Down choose, Enter resumes,
  Esc cancels", empty "No saved sessions found for this directory.", item primary = title or
  id, secondary `<shortId> | <directory>`, meta `<YYYY-MM-DD HH:MM UTC> | root` or `fork of
  <shortId>`, command `/resume <id>`; shortId = id if <= 18 chars else first 15 + "...");
  list = 50 newest root sessions of the cwd. `/resume <id>`: that session; `/continue` (no
  args): the latest of the cwd. Answer: "Resumed session <id>.\nDirectory: <dir>\nMessages:
  <applied>/<total>; parts: <n>; interrupted tools: <n>" and the transcript is redrawn.
  `/new` (alias `/clear`): new session, "Started new session <id>."; with args "Usage: /new".
  The TUI generates an LLM title by default (TUI_TITLE_GENERATION_CONFIG = {}).

### Design: the first stage (smallest faithful)
1. Data root (COORDINATOR DECISION, see open decisions). `chat_store::session_db_path(env,
   cwd) -> Result<String, String>` ports getSessionDbPath: `ZCODE_SESSION_DB_PATH` /
   `ZCODE_SESSION_DB`, `~/` expansion, relative -> cwd, else the default.
2. Store opened at start: `ScreenStore::open(db_path) -> Result<ScreenStore, String>` over
   `zc_adapters::storage::session_store::SqliteSessionStore::open_startup` (WAL, busy 5 s, the
   23 migrations). Failure: the screen runs unsaved and shows one notice (deviation: the
   original exits).
3. The session row is created at the first prompt (as the original), with the entries
   model_selection and execution_state. Each turn is written as it happens, in the pinned
   order and row shapes above, from the turn thread (synchronous, as the original awaits).
4. Todos through the real repository: `ScreenStore::session_port() -> Arc<dyn
   ToolSessionStore>` (read_todos/update_todos = todo table; get_session/messages = the
   store), so ReadSessionContext finds the current session (after its first prompt) and every
   earlier one by id.
5. List and reopen: `--resume <id>`, `--continue`/`-c`, `/resume` (bare: the list), `/resume
   <id>`, `/continue`, `/new` and `/clear` (= new session, message as the original). Reopen =
   load rows -> the screen's items (user rows, replies with thinking/answer/tool rows, hidden
   reminders/notices), the todo list (sidebar), mode + plan flag (execution_state entry), and
   the session id; the next request is built from those items, so the model reads the saved
   history (pinned rule: what was not saved is not replayed).

### chat_store.rs API (lane t2 writes; lane t3 calls)
- `pub fn session_db_path(env: impl Fn(&str) -> Option<String>, cwd: &str) -> Result<String,
  String>`; `pub const RESUME_CONTINUE_CONFLICT: &str` ("--resume and --continue cannot be used
  together."); `pub fn no_resumable_session(cwd: &str) -> String`.
- `pub struct ScreenStore` (Clone; Arc<SqliteSessionStore> inside): `open(db_path)`,
  `list_sessions(directory, limit) -> Result<Vec<SessionInfo>, String>` (roots, newest first),
  `latest_session(directory)`, `load(session_id) -> Result<LoadedSession, String>`
  ("Session not found: <id>"), `session_port() -> Arc<dyn ToolSessionStore>`,
  `set_execution_state(&SessionFacts, mode, plan_enabled)`, `set_model(&SessionFacts, model)`
  (both only once the row exists), `begin_turn(&SessionFacts) -> TurnRecorder`.
- `pub struct SessionFacts { session_id, start_directory, model_id, provider_id, mode,
  plan_enabled, env_info, tool_names, version }` (what the rows carry; built by lane t3 from
  ChatSession).
- `pub struct TurnRecorder` (one per turn, moved into the turn thread; every call returns
  Result<(), String>): `user_prompt(text)` (row on first use + prompt message),
  `task_notice(body)` (persistSyntheticUserNoticeForSession, source task_notification),
  `reminder(source, body)`, `follow_up(text)`, `continuation(text)` (shapes pinned in the
  build stage), `step_started(cwd)`, `reasoning(text, start_ms, end_ms)`, `text(text,
  start_ms, end_ms)`, `tool_pending(call_id, tool, input, declaration_index)`,
  `tool_running(call_id)`, `tool_settled(call_id, &ToolExecutionResult)` (settleToolResults'
  state block), `step_finished(finish, usage)`, `turn_ended(outcome)` (updateSession
  lastOutcome + timeUpdated).
- `pub struct LoadedSession { info: SessionInfo, items: Vec<RestoredItem>, todos:
  Vec<TodoItem>, mode: Option<(String, bool)>, model: Option<String>, counts: ResumeCounts }`;
  `pub enum RestoredItem { User(String), TaskNotice(String), Reply(Vec<RestoredPart>) }`;
  `pub enum RestoredPart { StepStarted, Reasoning(String), Text(String), Tool(RestoredTool),
  Reminder { source, body }, Continuation(String), FollowUp(String), StepFinished }`;
  `RestoredTool { call_id, tool, input, status: Completed { content } | Error { content,
  message } | Interrupted, display: Option<Value> }` (screen-neutral: lane t3 turns them into
  its PartChange/ToolCall rows with its own row builder).
- Texts: `format_resume_result(id, directory, &ResumeCounts)`, `format_new_session_result(id)`,
  `session_list_text(&[SessionInfo])` (the selection's rows as a notice, see D4).
- Helpers ported inside it unless R16 grants the real files: titleFromInput, slugify,
  projectIdFromDirectory (runtime/helpers/project.ts), buildExecutionStateEntry
  (runtime/execution-state.ts), shortId/formatTime (command-center/utils.ts).
- Tests in a `#[cfg(test)]` module of chat_store.rs: scratch database beside the test
  executable, expected rows from the probe; never the real root (no new test file needed).

### Out of the first stage (and why)
- usage tables model_usage/tool_usage/turn_usage: no reader on the screen; statistics only.
- LLM title generation: an extra request to the single local endpoint; first_input title only.
- shell environment snapshot entry; agent listing reminder (no Agent tool on the screen).
- forks, `/fork`, `/rewind`, revert, soft delete, session-input ledger, goals, workflows,
  input history table (up/down recall stays in memory), media attachments.
- readFileState / serialization / display in completed tool metadata: the port's
  `ToolExecutionResult` has no such fields (R17); consequence: after a reopen an Edit needs a
  fresh Read, and Write/Edit rows reopen without their diff box.
- the selection panel (zc_tui app_selection_panel.rs, app_selection_state.rs are skeletons):
  bare `/resume` prints the list as a notice with full `/resume <id>` commands (D4).

### Open decisions (coordinator)
- D1 data root: (a) the original's `~/.zcodium/cli/db/db.sqlite`, shared with a real ZCodium:
  both programs write one WAL file (busy wait 5 s each; rows are per session, but the same
  session open in both at once interleaves with no lease); each lists the other's sessions of
  the same directory in /resume; a NEWER ZCodium's extra migrations are ignored by the port's
  runner (unknown applied ids are skipped), after which the port inserts with the older column
  set (fails on any new NOT NULL column without default) ; an older ZCodium reads a port-made
  database unchanged (same ids + checksums); a changed historical migration SQL ->
  "Migration checksum mismatch: <id>" -> unsaved run. (b) a polybius root with the same layout,
  `~/.polybius/cli/db/db.sqlite` (backups `~/.polybius/backup`), with the ZCODE_ variables still
  honoured to point at ZCodium's file on purpose. Recommendation: (b).
- D2 modelSelection.providerId for the screen's endpoint (ZCodium cannot rebuild a model from
  an unknown provider when it resumes a polybius session).
- D3 write failure mid-turn: original fails the turn; proposal: one error notice, saving stops
  for the run, the conversation goes on.
- D4 bare `/resume` as a notice list (now) or the selection panel ported first.
- D5 `version` value (polybius's version proposed); D6 `/clear` becomes `/new` (today it only
  clears the screen).

### Still to pin in the build stage (probe before each test)
Escape mid-stream and mid-tool (cancelled/interrupted parts, lastOutcome values,
interruptedToolCount), plan-mode reminders, continuation and follow-up rows, task_notification
rows through the runtime, denied and invalid-input tool states, resumed request vs the screen's
history_messages, the env precedence of the two ZCODE_ variables in a real environment.

## Brief 3, part 3: completion notices -- lane t2's side done (STOP: report); call = R14
- Probe `lanes/t2/notice_probe.ts` (original): mid-turn each notice is its own user message
  `<system-reminder>\n{TASK_NOTIFICATION_PREFIX}{notice}\n</system-reminder>` after the whole
  tool-result batch (drained before the step's reminders, only after the turn's first
  request); idle: all pending notices joined by "\n\n" in one such message that starts a turn;
  with mid-conversation system on, mid-turn notices merge into one `system` message (not the
  screen's case). A Bash notice escapes every `<`, so the builder's tag escaping never applies.
- polybius chat_tools_exec.rs: `BackgroundTaskNotice`, `TASK_NOTIFICATION_PREFIX` (copy of
  incoming-message.ts's text, lane t3's unported file), the tracker's queue (`NoticeQueue`),
  `ExecPorts::take_background_task_notices()` (mid-turn bodies),
  `take_background_task_notice_batch()` (idle body), `set_background_task_notice_wake(..)`.
  DECISION: `cancel_background_tasks()` (Escape, exit) claims the notices of the tasks it stops:
  no notice and no wake follow a user's stop (ZCodium does not stop on Escape, so it never
  wakes the model after one); TaskStop by the model still notifies, as in ZCodium.
- Test bash_tool `completion_notices_are_handed_out_once_in_the_original_form`: idle batch of 2
  (failed exit 3 + completed), handed out once, registry notified; mid-turn 2 bodies (completed
  + TaskStop "was stopped"); Escape: no wake, no notice. task_output test pins `parse.defaults`
  again (R13 fixed by the coordinator).
- Checks 2026-12-01: `fmt-mine` clean; `clippy-mine` zc-core, polybius: none; `mine` 0/0;
  tests zc-libs 150, zc-core 160, zc-adapters 113, polybius 63 unit + agent_loop 4 + approval 22
  + bash_tool 17 + file_tools 3 + home_file 3 + tools 3, 0 failed; bash_tool 5 repeated runs
  17/17 each, 1.97-2.02 s.
- Not ported: the batch's `originMeta` title (titles joined by a middle dot, "+N"; no row of the terminal screen shows
  it), the session-input ledger, the stale-branch drop (no rewind on the screen).

## Brief 3, part 2: TaskOutput, TaskStop, background tracking -- done (STOP: report)
- zc-core (whole files unless named): background_task_registry.rs, background_tasks.rs (Bash and
  generic execution-port path), task_output.rs, task_output_bash.rs, task_output_projection.rs,
  task_stop.rs (+ BackgroundTaskControlPort types from the original's tool/types.ts),
  bash_background_lifecycle.rs: seam `RuntimeTaskPorts` + `runtime_task_ports(context)`
  (REQUESTS R12).
- polybius chat_tools_exec.rs: LazyExecutionAdapter holds the session's
  InMemoryRuntimeTaskRegistry, the BackgroundTaskTracker (made with the adapter, closed with the
  port) and a projection of the tracker's event payloads; the Bash entry's handler is wrapped to
  track a backgrounded call (the executor's step after the handler); ScreenBackgroundTaskControl
  ports the local_bash branch of runtime/methods/background.ts stopBackgroundTask; TaskOutput and
  TaskStop are registered after Grep (request order is the provider-visible order anyway).
- Probe `lanes/t2/task_tools_probe.ts` (original TaskOutput/TaskStop handlers with fakes, and the
  original BackgroundTaskTracker on the original adapter: 3 background commands).
- Tests (all values from the probe): zc-core task_output 3 (handler: 11 probe cases incl. the
  30,000-byte running prefix, stdout+stderr files, same-file stderr, 8 MiB tail with
  "[1024KB of earlier output omitted]", snapshot-text fallback, timeout, removal, abort, progress
  event), task_output_projection 1, background_tasks 1; polybius bash_tool +3:
  golden TaskOutput/TaskStop definitions; TaskOutput/TaskStop on the screen's call path (unknown
  ids, not_ready with the first line, TaskStop text and key order, process group gone from /proc
  within 4 s, success/killed/exit 137/"Execution cancelled", second stop "is not running (status:
  killed)"); the tracker vs the original (registry states, 3 notification texts, origin meta,
  started/completed key sets and statuses).
- Deviations: the command in TaskStop's success text comes from the tracker's started payload,
  as the original's projection gives it (`commandFromRuntimeTask` of background.ts, read, not
  run: the original runtime was not started); TaskOutput's unknown-id
  check runs in the handler (after permission) not in validateInput (no registry there, R12);
  tracker events stay inside the port (no event log), session id empty; no stop events
  (cancelRequestedAt) appended; no logger. Subagent/workflow tracking not ported (module text).
- Found: R13 (absent `block` rejected by the contract's schema).
- Checks 2026-12-01 (lane t3's files as they were): `fmt-mine` clean; `clippy-mine` zc-core and
  polybius: none; `mine` whole build 0 errors 0 warnings; tests: zc-libs 150, zc-core 157,
  zc-adapters 113, polybius 62 unit + agent_loop 4 + approval 22 + bash_tool 16 + file_tools 3 +
  home_file 3 + tools 3, all passed, 0 failed; bash_tool repeated 5 times: 16/16 each,
  1.97-1.98 s.
- NOT DONE (part 3, not started by order): the notification queue on the screen
  (`enqueue_background_task_notification` is None), delivery to the model.

## Brief 3, part 1: runtime task registry, notification text, notification policy -- done
- zc-core runtime_task/registry.rs (whole file): RuntimeTaskType, usage, pending messages,
  message sink (Arc, equal by identity), RuntimeTaskSnapshot (SubagentTaskSnapshot's fields
  flat), trait RuntimeTaskRegistry, InMemoryRuntimeTaskRegistry (stamping of off-peak id and
  branch generation, Map order + JS object key order in `all()`, listeners as a Set by Arc,
  blocking waits through zc_rt deferreds, cancel = Err(reason) and the waiter is dropped),
  is_terminal_runtime_task(status), has_running_background_runtime_task.
  Decision: `update`'s patcher runs under the registry lock (atomic claim, as single-threaded
  JS); listeners and waiter resolution run after the lock is released.
- notification.rs (whole file except the provider-stop block, see below): every task type's
  shape, workflow guidance (all 3 terminal words x 5 stop reasons + fallback), usage lines,
  120,000 UTF-16 cap, escapeXml / local-bash escaping. Em dashes of the original's guidance are
  written `\u{2014}` in the source.
- notification_policy.rs (whole file).
- Probe `lanes/t2/runtime_task_probe.ts` (original): 37 registry/policy lines, 27 notification
  cases (UTF-16 length + FNV-1a 64; 3 also in full) incl. astral characters cut at the cap.
  Rust tests: registry 4, notification 2 (27 cases), policy 1 (48-row table): 7 passed, all
  values equal on the first run. `clippy-mine -p zc-core` none.
- NOT PORTED: notification.ts's re-exports of workflow-notification-copy.ts and the
  provider-stop `<error>` block (`formatWorkflowProviderStopError`): that file is lane t3's
  skeleton (REQUESTS R11). Unreachable on the screen (no workflows).

## User's decision 2026-12-01 (coordinator 03:12): the interim unread-command rule is gone -- done
- Removed from zc-core bash.rs: `INTERIM_UNREAD_DANGEROUS_RULE` ("safety.bash.unread-command"),
  its helper `may_hold_dangerous_command`, the `Unsupported` arm in
  `resolve_bash_permission_capability`, the doc bullet, the unused `analyze_bash_command` import.
  A line the shell parser rejects carries no user-approval rule in guarded mode (the screen's
  yolo), as in the original. Kept: the matcher's rules for lines the parser reads (`rm -rf build`
  still asks once in yolo); the build-mode deviation (an early-stopped line is not read-only).
- Original pinned (`./x js lanes/t2/capability_probe.ts`, guarded): `rm -rf 'unterminated` none,
  `ls; valueOf; rm -rf build` readOnly; the port answers no rule for both (the second is not
  read-only here, so its capability is none; guarded runs it without a question either way).
- Tests: zc-core `--lib bash` 42 passed; polybius bash_tool 13 passed (guarded part now: `ls; rm
  -rf y` asks with safety.bash.remove-critical-path and `y` stays; `ls; valueOf; rm -rf y` runs
  without the panel and `y` is gone; recorded rules = [remove-critical-path] only). `mine -p
  zc-core` 0/0, `clippy-mine -p polybius` none. Lane t3's chat_tools.rs still names the rule in
  two doc comments and one decision test (coordinator tells lane t3).

## Block B -- part 1 done (background commands), part 2 BLOCKED on R9
- BLOCKED on R9 (REQUESTS.md): TaskOutput, TaskStop (via backgroundTaskControlPort ->
  runtime/methods/background.ts stopBackgroundTask), the background tracker
  (executor/background-tasks.ts, background-task-registry.ts) and the completion notifications
  all read/write RuntimeTaskRegistry (runtime_task/registry.rs, owned by t1/t3, skeleton).
  Until then the Bash result still says "You will be notified when it completes" (the
  original's text) but no notification comes; the model can Read the output file.
- DONE: zc-adapters node_execution_adapter_lifecycle.rs (start, runBashWithBackgroundLifecycle,
  getBackgroundTask, waitForBackgroundTask, cancelBackgroundTask, readBackgroundBashOutput,
  plus cancel_all_background_tasks), base.rs records + `new_shared` (weak self-reference) +
  close stops/joins background tasks, run.rs RunHooks (on_exit, progress off in background),
  results.rs normalisers, execution_adapter_types.rs lifecycle types, node_execution_adapter.rs
  port methods (shared adapter only).
- DONE: bridge (R4) in polybius chat_tools_exec.rs: LazyExecutionAdapter (shared adapter) is
  ExecutionPort + BashBackgroundLifecycleExecutionPort + BackgroundControl; `ports_with`;
  `ExecPorts::cancel_background_tasks`. Lane t3 must call it on Escape and exit (R10).
- Original's text pinned by lanes/t2/background_probe.ts (original Bash handler on its own
  adapter): explicit and auto-on-timeout both answer "Command running in background with ID:
  exec_<uuid>. Output is being written to: <root>/<session>/<call>-stdout.log. You will be
  notified when it completes. To check interim output, use Read on that file path."; snapshot
  running with a pid; cancelBackgroundTask -> cancelled.
- Behaviour change on the screen (as the original with a lifecycle port): a command that
  overruns its time limit moves to the background instead of being stopped (test renamed
  `echo_a_failure_and_a_command_moved_to_the_background_at_its_time_limit`).
- Tests: bash_tool 13 passed (new: the time-limit move, and
  `background_commands_run_on_and_the_stop_of_the_screen_kills_their_process_groups`: two
  background tasks, process groups read from /proc/<pid>/stat field pgrp, all members gone
  within 4 s of cancel_background_tasks, statuses cancelled); 5 repeated runs 13/13 each,
  1.95 s per run.
- Deviation (user's order): Escape stops background tasks; in the original they survive Escape.
- Checks 2026-12-01 (lane t3's files in the tree as they were): `clippy-mine` on zc-libs,
  zc-core, zc-adapters, polybius: none; `mine`: 0 errors, 0 warnings whole build; tests:
  zc-libs 150, zc-core 143, zc-adapters 113, polybius 59 unit + 4 + 19 + 13 (bash_tool) + 3 +
  3 + 3, all passed, 0 failed.
- Not ported in the adapter (named in execution_adapter_types.rs): the piped-execution hooks
  of the lifecycle (onPersistedLimit, shouldStopOnPersistedLimit,
  sharePersistedOutputLimitAcrossStreams, shouldRetainExecutionAfterRootExit); the screen only
  sends Bash commands (one output file) to the background.

## Registry wired in (after the coordinator's commit 5c2cd75, R6 + R7 done) -- done
- generated/bash_command_registry.rs: `include_str!("bash_command_registry.json")`. Lazy: the
  first lookup indexes the top-level object with one byte scan (key -> value span), a node is
  parsed from its span on first request; test compares all 707 lazy nodes with the full parse.
- Release measurements (`ZC_LANE=t2 ./x test -p zc-core --release --lib embedded_registry --
  --nocapture`, 3 runs): full serde parse 71,169 / 71,177 / 72,330 us; index scan 1,700 / 1,729
  / 1,744 us; first lookup of `git` (index + node) 2,046 / 2,072 / 2,072 us. (Before the lazy
  index: 5 full parses in one run 116,142 / 41,336 / 40,236 / 50,894 / 65,228 us.)
- Release binary (`ZC_LANE=t2 ./x build -p polybius --release`, same code, only the data
  constant switched): `"{}"` 16,295,536 bytes, embedded 18,204,272 bytes: +1,908,736 bytes for
  1,906,184 bytes of JSON.
- tool_perf: safe command name through `has_bash_command_registry_entry`; bash_output tests
  now expect `echo` / `cd` (original: classifySafeCommandIdentity("echo hello") =
  {"count":1,"name":"echo"}, ("cd /") = {"count":1,"name":"cd"}).
- Registry table (lanes/t2/registry_probe.ts): 72 rows of suggested rules + safe name + count,
  combined e7ecd159, equal. `ZC_LANE=t2 ./x test -p zc-core --lib`: 142 passed, 0 failed.

## Block A, piece 1: unbash 4.0.1 port (crates/zc-libs/src/bash) -- done
- types.rs, chars.rs, word.rs, parts.rs, lexer.rs, arithmetic.rs, parser.rs: the whole package
  except printer.js (not used by ZCodium's analysis; no skeleton). UTF-16 code units throughout.
- Proof (`ZC_LANE=t2 ./x test -p zc-libs --lib bash::`, 3 tests pass):
  - differential table: 288 hand cases x 4 variants (plain, inside `$( )`, inside a function
    body, as a here-document body) = 1152 rows, tree as JSON on both sides (getters of
    ArithmeticCommand/ArithmeticFor included), combined FNV digest 5e5a1295 equal;
  - seeded random rows (xorshift32 over 150 fragments, 1 to 16 each): 4000 pinned (a2217d67);
    one-off sweeps 30000 (fc6488f5) and 100000 (610451c0) equal on both sides;
  - probe: `./x js lanes/t2/unbash_probe.ts [--random [N]] [--rows | --show N | --throws]`; it
    reads the case and fragment blocks from parser.rs (one input list for both sides);
  - nesting limit test: every recursive construct past the limit on a 1 MiB thread.
- Quirks of the original found by running it, kept as they are (they are the parser's
  behaviour; the policy consequences are decided in the analysis, see below):
  - `toString` / `valueOf` in command position are found on Object.prototype by the
    reserved-word lookup: the script ends there silently (`ls; toString; rm -f x` parses to
    `ls` alone, no error). Same for a list terminator in command position: `ls; fi; pwd` and
    `ls; then pwd` parse to `ls` alone, no error.
  - a here-document's target word carries stale positions (targetPos of an earlier token).
  - `(( a = 1 + 2 )) > out`: the node takes position and (empty) body of the token after the
    redirect (the parser keeps a reference to a reused token object).
  - `echo >` gets the previous word's text as target content.
- Deviations (all named in the module texts):
  - The original loops forever on `$'...\` with the backslash last in its window; here the
    parse fails (`ParseFailure`) or the word is `unresolved`.
  - Nesting deeper than MAX_NESTING = 48 levels (measured: about 0.8 MiB of debug-build stack
    at the limit, nested `if` the worst) fails; JavaScript goes on until its stack runs out.
  - Word parts are computed when the word is built, under a child context; a word whose parts
    cannot be computed (the original would throw a stack overflow or hang when it reads it,
    e.g. an unterminated backtick ending in `>`) is marked `unresolved` instead of failing the
    parse (the original only fails when the word is read, and drops some words unread).
  - Lone surrogates (left by the original's `slice(..., pos - 1)` of an unterminated
    construct ending in an astral character) become U+FFFD; the probe applies the same mapping
    before hashing, so the table pins everything else.
- Request: crates/zc-libs/src/bash/mod.rs still says "NOT YET PORTED" (REQUESTS.md R6).

## Block A, piece 2: analyzeBashCommand on the parser (bash_command_parser.rs) -- done
- Whole file ported. Differential table (lanes/t2/parser_subset_probe.ts, now reading the case
  block ANALYSIS_CASES + 3000 seeded random rows from ANALYSIS_FRAGMENTS out of the Rust file):
  3094 rows, JSON.stringify(analysis) digests equal (combined 0d01cf15). It replaces the
  446-row simple-subset table of 2026-11-26.
- SAFETY DEVIATION (probe lanes/t2/early_stop_probe.ts): unbash stops at a token that cannot
  go on in command position (`fi`, `done`, `then`, `)`, `;;`, `toString`, `valueOf`) and the
  original drops the rest silently: `ls; valueOf; rm -rf build` is judged read-only (runs
  without approval in build mode) and not dangerous in guarded mode, while bash runs the rm.
  Here `Script.unparsed_rest` is set and the analysis is unparseable (asks).
- Where the original throws or hangs while reading a word (only possible through the ANSI-C
  loop in a substitution, e.g. `echo $(echo $'a\x`; `timeout 8` exit 124), the analysis is
  unparseable. `a \`b>` answers as the original (the recursing word is never read).

## Block A, piece 3a: read-only policy -- done
- bash_readonly_policy*.rs (types, flags x5, simple commands, git subcommands x2, multiword x2,
  commands, callbacks, git callbacks, argv, argv_direct, argv_flags, argv_git, argv_io),
  bash_git_runtime_safety.rs, bash_semantics.rs (isSearchOrReadBashCommand,
  isBashReadOnlyCommand, isSimpleReadOnlyBashCommand, isRuntimeReadOnlyBashCommand,
  hasBestEffortWritePattern; the file is complete).
- Tables generated from the original's runtime values by lanes/t2/readonly_tables_gen.ts
  (FlagSet per kind; spreads resolved).
- Differential table lanes/t2/readonly_probe.ts: every policy prefix x 76 suffixes + 150 lines =
  11998 rows, six verdict bits per row, combined a47951e0 equal.
- bash_semantics tests updated to the original's values now that the parser reads them
  (`[ -f x ]` exit 1 = "Condition is false", `cat f | grep x` = "No matches found",
  `mkdir a && cd a` silent; pinned by running the original).
- Deviations: git runtime safety does not NFC-normalise paths; X_OK is the mode's execute bit.

## Block A, piece 3b: rule policy, registry, capability -- done (registry data missing)
- bash_command_rule_evaluator.rs, bash_command_permission_policy.rs: done (values of
  lanes/t2/rule_policy_probe.ts in the test). generated/bash_command_registry.rs: types, JSON
  parser, lookup; THE DATA IS NOT EMBEDDED (1.9 MB, file outside the list, REQUESTS R7): no
  stable prefix outside the policy's overrides (`pnpm --dir x run lint` gives the exact command
  instead of `pnpm run lint:*`); tool_perf categories stay "other".
- bash.rs: `resolve_bash_permission_capability` = the original (guarded rule first, then the
  read-only capability in every mode) plus the guarded deviation below;
  `is_bash_input_read_only`, `is_bash_input_concurrency_safe`, `check_bash_input_permissions`.
- Guarded mode now (piece 4 of the brief): the interim rule `safety.bash.unread-command` stays
  only for a line the parser REJECTS (parse error, or stopped early) that holds a dangerous
  word; the original runs such a line without a question (deviation). Lines the parser reads
  get the original's rule or none (`(rm -rf x)`, `if ...` stay unsupported and run, as in the
  original). Tests: bash.rs guarded test and guarded/command.rs table now state the original's
  answers (lanes/t2/capability_probe.ts, lanes/t2/guarded_probe.ts rows 122-137).
- `ZC_LANE=t2 ./x test -p zc-core --lib`: 127 passed, 0 failed.

## Block A, piece 5: screen proof -- done
- crates/polybius/tests/bash_tool.rs `read_only_commands_run_without_the_panel_and_the_rest_asks`:
  build mode, `ls -la` and `cat f | grep x` run with no question (output checked); `rm f`,
  `ls; rm -rf y`, `ls; valueOf; rm -rf y` ask (rule `mode.build.*`), denied, nothing removed;
  guarded mode, `ls | wc -l` runs, `ls; rm -rf y` asks `safety.bash.remove-critical-path`,
  `ls; valueOf; rm -rf y` asks `safety.bash.unread-command`. bash_tool: 12/12 pass.
- Lane t3: no code change needed (REQUESTS R5b; doc comments in chat_tools.rs are stale).

## Checks of Block A (2026-11-30, lane t3's files in the tree as they were)
- `ZC_LANE=t2 ./x fmt-mine`: applied. `clippy-mine -p zc-libs -p zc-core -p zc-adapters -p
  polybius`: no findings. `mine` (same crates): 0 errors, 0 warnings in the whole build.
- `ZC_LANE=t2 ./x test -p <crate> --no-fail-fast`: zc-libs 150 passed; zc-core 130 passed;
  zc-adapters 104 passed; polybius 57 unit + 4 + 14 + 12 (bash_tool) + 3 + 3 + 3 integration
  passed. 0 failed anywhere.

## Not verified
- No live model, no `polybius chat` run (forbidden for lanes).
- printer.js of unbash not ported (unused by the analysis).

Stage 1 (foreground Bash) is done and installed. Then, by the user's order, the guarded block
and the search tools (Glob, Grep; below) are done. Stages 2 and 3 not started.

## Guarded block (simple analysis, guarded matcher, runtime capability)
- bash_command_parser.rs: real analysis for the simple subset (one command of literal words:
  ASCII letters/digits, `- _ . / , : = @ % + ^`, non-ASCII alphanumerics; spaces/tabs between
  words; leading/trailing spaces, tabs, line feeds; first word without `=` and not a reserved
  word). Proven against unbash by a differential table: 446 generated inputs
  (lanes/t2/parser_subset_probe.ts, mirrored in the Rust test); 370 are a single plain command
  in the original, the port reads 287 of them, and all 287 equal the original's analysis byte
  for byte (SHA-256 of JSON.stringify, positions included). Everything else stays unparseable.
- guarded/command.rs, options.rs, wrappers.rs, git.rs, find.rs: done (POSIX and Git Bash).
  121 probed simple commands give the original's verdict, rule and range; the 16 probed
  commands beyond the subset answer Unsupported here (the original matches 12 of them).
  guarded/cmd.rs, windows_delete.rs: not ported (Windows; CMD dialect and Git Bash robocopy
  answer Unsupported).
- bash.rs `resolve_bash_permission_capability`: guarded branch done + interim rule; read-only
  branch is stage 3. The call lane t3 must make: lanes/t2/REQUESTS.md R5.
- Unlocked on the result path (pinned by bash_core_probe.ts): `No matches found` etc. for exit
  status 1 of simple commands, silent commands (`mkdir a`, `cd /`), `sed -i` as Update.
  Still not (beyond the subset): `[ -f x ]`, `cat f | grep x`, `mkdir a && cd a`.

### What guarded mode does with a command the analysis cannot read (2026-11-26; SUPERSEDED
### 2026-11-30 by Block A piece 3b above: the rule now covers only lines the full parser rejects)
- ORIGINAL (permission/service.ts, probed with lanes/t2/guarded_probe.ts): only a `Matched`
  result yields `userApprovalRule`; `Unsupported` (the original's matcher could not read the
  command: a parse error, a subshell, an `if` block, an unknown wrapper option, an interpreter
  like `bash -c`) yields nothing, and guarded mode then ALLOWS the call without a question
  (`mode.yolo`, "Yolo mode bypasses permission prompts").
- THIS PORT (interim, until the full parser): the analysis reads far fewer commands, so
  Unsupported also covers commands the original matches (`rm -rf "build"`, `rm -rf $X`,
  `cd x && rm -rf y`, `rm -rf *`, `x=1 rm -rf y`, `rm -rf x &`). Therefore
  `resolve_bash_permission_capability` returns the interim rule `safety.bash.unread-command`
  for an unreadable command whose words could name a dangerous command (see R5), so guarded
  mode asks (single use). Unreadable commands without such a word (`ls | wc -l`) run without a
  question, as in the original. Net effect: every command the original asks about in guarded
  mode is asked about here too; a few more are asked about (`echo rm -rf x | cat`,
  `bash -c "rm -rf x"`).

## Files

### zc-core (crates/zc-core/src/tool/handlers)
- tool_perf.rs: done. Hand-written SHA-256 (zc-core has no hash dependency) gives the
  original's 13 probed `commandHash` values. Not ported (stage 3): the BASH_COMMAND_REGISTRY
  lookup of a single parsed command name (unreachable with the interim parser; answers "other").
- bash_command_parser.rs: done on the unbash port (Block A piece 2, 2026-11-30).
- guarded/command.rs, options.rs, wrappers.rs, git.rs, find.rs, word.rs: done (POSIX, Git
  Bash); cmd.rs, windows_delete.rs: not ported (Windows).
- bash_semantics.rs: done (2026-11-30).
- bash_metadata.rs: done.
- bash_image_output.rs: done for a context without an image processor port (the context has no
  such field yet); the resize branch comes with that port.
- bash_output.rs: done (`now_ms` passed in for the gh rate-limit hint; no context parameter).
- bash_model_content.rs: done (all 24 probed texts equal).
- bash.rs: done for the foreground. Not ported: command telemetry (PORTING section 7),
  resolvePermissionCapability / isBashInputReadOnly / checkBashInputPermissions /
  resolvePermissionRulePolicy (stage 3), applyBashReadFileStateEffects (stage 3), the
  embedded-search prelude in the request (no `embeddedSearch` context field).

### zc-adapters (crates/zc-adapters/src/exec)
- execution_utils.rs, execution_adapter_types.rs, output_encoding.rs, bash_output_preview.rs,
  bash_progress_poller.rs, bash_file_output.rs, process_tree.rs, bash_shell_provider.rs,
  execution_command.rs, cwd_capture.rs, embedded_search_prelude.rs, bash_startup_script.rs,
  shell_init_snapshot.rs, output_collector.rs, node_execution_adapter_base.rs,
  node_execution_adapter_results.rs, node_execution_adapter_process.rs,
  node_execution_adapter_run.rs, node_execution_adapter.rs, index.rs: done for the foreground,
  POSIX only.
- node_execution_adapter_lifecycle.rs: not ported (stage 2).
- bash_resource_telemetry.rs: not ported, by design (no telemetry).
- windows_executable.rs: not ported (Windows out of scope; zc_rt::child is Unix only).
- Windows branches of output_encoding (chcp), bash_shell_provider (Git Bash / CMD detection),
  execution_command (argv executable lookup, .cmd shims): not ported, named in module texts.
- bash_file_output.rs `diagnoseLostBashOutput`: not ported (needs statfs = unsafe libc, not
  allowed in zc-adapters); reports nothing.

### polybius
- src/chat_tools_exec.rs: done. `entries()` = [Bash] (timeout policy from the environment,
  description with embedded search on = golden). `ports()` = a lazily made NodeExecutionAdapter
  (no thread, no file until the first command), `bash_background` empty until stage 2.
- tests/bash_tool.rs: 7 tests, all pass.

## Decisions and deviations
- Direct file stdio: the original hands the output file's fd to the child as stdout and stderr.
  zc_rt::child only gives pipes, so the run prepends `exec >>'<file>' 2>&1` to the shell
  script (file pre-created by the adapter: O_APPEND|O_CREAT|O_NOFOLLOW, 0600) and appends what
  still reaches the pipes (login-profile output before that line).
- Stop semantics as the original: a stopped Bash run returns at once with exit code 143
  (timeout) or 137; SIGTERM to group + descendants now, SIGKILL 1.5 s later from a pending-kill
  thread joined by `close()`.
- /tmp: ZCodium puts Bash output files (bashOutputTempDir) and cwd capture files in
  os.tmpdir(). The screen uses TMPDIR when set and not under /tmp, else `<storage>/cli/tmp`.
  The adapter itself keeps the original default (os.tmpdir() of its environment) when no
  directory is given.
- Handler JSON output omits `perf` (non-enumerable in the original); the typed BashOutput
  carries it. Key order of the JSON output = contract (BashOutputSchema) order.
- Escape: the handler returns the adapter's cancelled output; ZCodium's executor shows the
  entry's cancellation message instead (request R1).
- The shell init snapshot creation runs `<shell> -c -l <script>` through run_child (10 s,
  1 MiB cap); non-zero exit, timeout or overflow = no snapshot (execFile rejects there too).
- Executable check of shell candidates: metadata + execute bit (no access(2) in zc-adapters).
- Generic (non-Bash) child stop: zc_rt supervisor kill_tree with 750 ms SIGKILL delay (signals
  descendants too, not only the group).

## Checks of the guarded block (2026-11-26, after 10:30)
- `ZC_LANE=t2 ./x mine -p zc-core`: 0 errors, 0 warnings; `clippy-mine -p zc-core`: none.
- `ZC_LANE=t2 ./x test -p zc-core --lib`: 102 passed, 0 failed (new: parser differential
  446 rows, guarded table 121 + 16 rows, capability, options, updated semantics/metadata/perf).
- `ZC_LANE=t2 ./x test -p polybius --no-fail-fast`: bash_tool 7/7, agent_loop 3/3,
  file_tools 3/3, home_file 3/3, tools 3/3 pass; 3 lib tests (chat_view x2, chat_tools
  `the_default_mode_decides_as_the_original`) and 2 approval.rs tests fail in lane t3's files,
  which t3 is editing at this moment (none of them calls lane t2 code).

## Search tools (Glob, Grep) -- done
- THE SWITCH: `polybius::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED` (const, false).
  false = the original's configuration with the embedded-search branch off: Bash (description
  "Avoid ... `find`, `grep`, `cat`, ..."), Glob, Grep. true = Bash alone with the golden
  description. `entries_for(bool)` builds either.
- Model's tool list now (provider order): Bash, Edit, Glob, Grep, Read, Write (plus whatever
  else the screen registers in its own lane).
- handlers/glob.rs, handlers/grep.rs: done; definitions equal the original (description and
  parameters pinned), every result text pinned by lanes/t2/search_probe.ts. Read-only, no
  approval, `permission: read` with `path`/`input` pattern sources, as Read.
- zc-adapters fs/index.rs `search` module: searchFiles (walk + glob matcher, newest first),
  searchText via `rg` from PATH (original's arguments + `-j1`, `--no-ignore-parent`,
  `--no-ignore-vcs` when the root has no `.git`) and the JavaScript engine as fallback when
  `rg` is absent or cannot start (ported: about 470 TypeScript lines of the fallback engine and
  its helpers). The bundled WASM engine and its worker seams are not ported.
- Grep numeric inputs are truncated to integers (the original passes `String(1.5)` to rg).
- tool/search/*.rs (description, exposure, history, local_projection, search): NOT ported;
  they are the deferred-tool search (ToolSearch, DeferredToolCall), not file search, and the
  screen offers no deferred tools.

## Search tools -- findings (probes)
- The original's decision (core/src/embedded-search/capability.ts, runtime/methods/
  embedded-search-branch.ts, handlers/index.ts registerBuiltInTools): the embedded-search
  branch is ON whenever Bash is available (constant ENABLE_EMBEDDED_SEARCH_BRANCH = true); it
  never depends on the search binaries. Then Glob and Grep are NOT registered and the Bash
  description allows find/grep. Its default backend (bootstrap/src/app/embedded-search-
  backend.ts) is native-binaries bfs/ugrep/rg (env overrides), and the injected shell functions
  fall back to the system find/grep when bfs/ugrep are absent. The only original configuration
  with Bash + Glob + Grep is the branch turned off by that global flag ("disabled_by_global_
  flag"): Bash with the embedded-off description + Glob + Grep, order Bash, Edit, Glob, Grep,
  Read, Write (probed). That is the configuration to build, per the coordinator's order.
- searchFiles: JavaScript walk + glob-to-regex, mtime order. searchText: the bundled ripgrep
  WASM (npm ripgrep 0.3.1 = ripgrep 15.1.0) in a worker, the JavaScript engine as fallback when
  the WASM cannot run. Under bun the worker cannot resolve "ripgrep"; the probe runs the same
  call in-process through setRipgrepWorkerFactoryForTests. Real-engine answers differ from the
  JS fallback (honours .ignore, rg walk order for content/count, multiline lines).
  Plan: rg on PATH (15.2.0 here) with the original's arguments plus `-j1` and
  `--no-ignore-parent` (the single-threaded order and the preopen boundary of the WASM build),
  JS engine when rg is absent; fixture and expected texts in lanes/t2/search_probe.ts.

## Checks of stage 1 (2026-11-26)
- `ZC_LANE=t2 ./x mine -p zc-core -p zc-adapters -p polybius`: 0 errors, 0 warnings (whole build).
- `ZC_LANE=t2 ./x clippy-mine -p zc-core -p zc-adapters -p polybius`: no findings.
- `ZC_LANE=t2 ./x fmt-mine`: applied.
- `ZC_LANE=t2 ./x test -p zc-core -p zc-adapters`: 90 + 104 lib tests pass (31 new t2 tests in
  zc-core, 25 in zc-adapters exec).
- `ZC_LANE=t2 ./x test -p polybius`: all pass (42 unit, bash_tool 7, other integration tests).
- bash_tool repeated 5 times before the zsh test was added: 30/30 pass, 1.06-1.07 s per run.

## Not verified
- No live-model run, no `polybius chat` started (forbidden for lanes).
- The real user environment (fish login shell, zsh picked from PATH, ~/.zshrc sourced into the
  snapshot): the snapshot path is tested with a scratch HOME only.
- Windows, macOS.
