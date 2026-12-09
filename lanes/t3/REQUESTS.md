# Lane t3 requests (files lane t3 does not own)

## 2026-12-02 (the `/resume` menu, the user's order)

R-T3-RESUME-1 (lane t2: `crates/polybius/src/chat_store.rs`) a read-only prompt count per saved
session, for the rows of the `/resume` menu (the coordinator's deviation 3: each row shows how
many prompts its session holds). Today `ScreenStore` cannot give it without harm:
`ScreenStore::load(id)` WRITES (it settles the session's admitted ledger rows as `discarded` /
`session_resumed` through `discard_admitted_inputs`, rewrites interrupted compaction timelines
through `recover_compact_timeline`, and marks the session persisted), and the read-only path
`session_port().messages(id)` returns every part of every message (tool outputs up to 30,000
characters each) for each of up to 50 listed sessions, while the classification of a prompt
lives in the private `restore_items`. So the menu shows no count yet (named in `chat.rs`).
1. Add `ScreenStore::prompt_counts(&self, session_ids: &[String]) -> Result<HashMap<String,
   usize>, String>`: for each id, the number of `RestoredItem::User` that `load(id)` would give
   (a user message whose `synthetic` is not true and that is not a `turnSteerDelivery: "guide"`
   follow-up inside an open reply; task notices, subagent messages, reminders and compaction
   rows do not count; prompts before a compaction do), computed without any write, without
   reading part bodies where the message rows suffice, ideally in one query for all ids. An id
   with no row, or a deleted session, is left out of the map.
2. Tests (lane t2): a session with two prompts and one queued follow-up steered into the turn
   counts 2; a session whose only turn is an idle task notice counts 0; the count equals
   `load(id).items` filtered to `RestoredItem::User` for the sessions of the existing reopen
   tests; the database file is byte for byte the same before and after the call.
3. Lane t3 then calls it once per opening in `chat::resume_menu_of` (polybius `chat.rs`) for the
   listed ids, and draws `  <n> prompt` / `  <n> prompts` (muted) after each row's name, kept
   visible when the name is cut, as `chat_view::CURRENT_SESSION_MARK` is; nothing else changes.

## 2026-12-02 (BRIEF-23 part 1: a configured session saved and reopened)

R-T3-SEL-1 (lane t2: `crates/polybius/src/chat_store.rs`) store and read back the registry
selection of a configured session. Today every row says `providerId` `polybius-endpoint`
(`SCREEN_PROVIDER_ID`, `model_selection(model_id)`), no level, and `LoadedSession` gives the
model id only, so a session reopened on a configured screen cannot go on with its provider and
level. Pinned on the ORIGINAL by `lanes/t3/resume_selection_probe.ts` (the CLI's own
`createTuiSubmitPrompt` on a scratch HOME, two openai-compatible providers `local/m1` and
`main/p1` with levels `disabled`, `enabled`; run line in the file; cases `switch`, `effort`,
`gone`, `gone-default`). P/M/L below = provider id, model id, reasoning level.
1. `SessionFacts` gains `selection: Option<zc_shared::model_selection::ModelSelection>`. `None` =
   the screen's own endpoint: every row exactly as today. `Some` = a configured session; lane t3
   fills it in `ChatSession::facts` from `ChatSession::selection()` (already built). Rows then:
   - every message that carries `modelSelection` today (prompt, follow-up, reminders, notices):
     `"modelSelection":{"providerId":P,"modelId":M,"options":{"reasoningLevel":L}}` and
     `"model":{"providerID":P,"modelID":M,"variant":L}` (`options` / `variant` left out when the
     selection has no level);
   - assistant message: `"modelId":M,"providerId":P` (no level);
   - `model_usage`: `provider_id` P, `model_id` M, `variant` L (`main_turn`; the original's
     `session_title` row has variant `disabled`);
   - the `runtime/model_selection` entry: `{"modelSelection":{"providerId":P,"modelId":M,
     "options":{"reasoningLevel":L}}}` when the session row is created (case `gone`), and
     `{"modelSelection":{"modelId":M,"providerId":P,"options":{...}}}` (this key order,
     `persistSessionModelSelection`) when a persisted session switches.
2. `ScreenStore::set_model(session_id, model_id)` -> wanted `set_selection(session_id,
   &ModelSelection)` (or `set_model` taking the selection). The original rewrites the entry on
   `/model` AND on `/effort` (case `effort`: after `/effort disabled` the entry holds
   `disabled`; bootstrap session-facade.ts `setModel`, `setThoughtLevel`).
3. The model-change timeline row, on `/model` only (none on `/effort`, case `effort`): written at
   the START of the next turn, before its prompt message (core turn.ts:665
   `persistPendingModelChangeTimeline`). An assistant message, keys `role,time,parentID,modelId,
   providerId,mode,planEnabled,agent,path,cost,tokens,finish,semantics`, P/M of the new model,
   `finish` `completed`, semantics kind `timeline_event`; one part `{"timelineType":
   "model_change","display":"separator","status":"completed","anchorMessageId":<the latest
   conversation message id>,"time":{"start":t,"end":t},"type":"timeline","toModel":
   {"providerID":P,"modelID":M,"variant":L,"label":"P/M"},"fromModelSelection":{"providerId":
   "local","modelId":"m1","options":{"reasoningLevel":"enabled"},"label":"local/m1"},
   "toModelSelection":{"providerId":P,"modelId":M,"options":{"reasoningLevel":L},"label":
   "P/M"}}` (`anchorMessageId` absent when the switch came before the first turn, case `gone`).
   Pending-change rule (timeline-persistence.ts `recordPendingModelChange`): the first `from` is
   kept across several switches before a turn; a switch back to that `from` drops the pending
   row. Wanted: `record_model_change(session_id, from: Option<&ModelSelection>, to:
   &ModelSelection)` which lane t3 calls on every `/model` switch, written by the store at the
   next turn's start.
4. `LoadedSession` gains `selection: Option<ModelSelection>`: the last `runtime/model_selection`
   entry as `readSessionModelSelection` reads it (bootstrap/src/app/session-store.ts:50): the
   complete selection when it parses, else `{providerId, modelId}` alone when those parse, else
   `None`. (`model` can stay.)
5. For information: a configured session reopened with a selection the registry no longer has
   stays unbound in the original; its prompt fails with `Model creation failed` and the original
   stores that prompt with `"model":{}` and no `modelSelection` (case `gone-default`, H.db.msg4).
Lane t3's side is built against 1 to 4: `ChatSession::selection()`, the restore on reopen
(`chat::apply_reopened_selection`); once the API exists lane t3 wires `facts`, `/model`,
`/effort` and `reopen_session` to it (each a one-call change) and adds the end-to-end tests.

## 2026-12-02 (BRIEF-22 part 3: profiles on a configured provider, `/model` and `/effort`)

R-T3-CFG-4 (lane t4: `crates/polybius/src/chat_config.rs`) the provider label of `/model`'s
list. The original lists each registry model as `- <provider>/<model> (<model>; <providerLabel>)`
with `providerLabel = provider.providerName ?? provider.providerId` (`toModelOption`,
bootstrap/src/app/provider-registry-selection.ts:184; pinned by `lanes/t3/model_command_probe.ts`
case `two`: a legacy provider with `name: "Main server"` lists `- main/p1 (p1; Main server)`).
`ScreenConfig::registry_models()` gives ids only, so the screen prints the provider id
(`chat::model_options`, `ModelOption::provider_label`): right for a provider without a name (the
llama example), wrong for a named one. Wanted: `ScreenConfig::provider_label(&self, provider_id:
&str) -> Option<String>` returning the registry provider's `provider_name` (or a label field in
`registry_models`). Lane t3 then sets `provider_label` from it, and the test
`configured_start::model_and_effort_switch_a_configured_session_and_save_the_selection` asserts
the probe's `- main/p1 (p1; Main server)` line (today it leaves that line out).

## 2026-12-02 (BRIEF-21 part 2: feature switches, network, theme and locale, instruction files)

R-T3-CFG-2 (lane t4: `crates/polybius/src/chat_config.rs`) whether a configuration layer set
`modelStream.idleTimeoutMs`. The loaded port is built from the merged JSON at the System scope
(`config_factory.rs` line 376, as the original's `createConfigPort(merged)`), so no key keeps the
layer it came from. The screen applies the stream idle limit only when a file sets it (the
default 600,000 ms is not applied: the screen had no idle limit before the configuration, and
the user's long prompts can keep a server silent for minutes). Today `chat::endpoint_network`
applies it when the value differs from 600,000, so a file stating exactly 600,000 is missed.
Wanted: `ScreenConfig::model_stream_idle_timeout_set(&self) -> bool` (true when the user or a
project file names `modelStream.idleTimeoutMs` with a valid value and no later layer replaced it),
in the manner of `sources().user.has_ui_locale`. The screen then calls it instead of the
comparison.

R-T3-CFG-3 (lane t4: `crates/polybius/src/chat_config.rs`) the file `/locale` writes. The
original's session `setLocale` (bootstrap `session-facade.ts` line 742) writes
`getLocaleConfigPath(configResult)` (`locale-selection.ts`): the project file that declares
`ui.locale` (`sources.project.ui_locale_path` when `has_ui_locale`), else the user file.
`ScreenConfig::save_locale` always writes the user file (`get_default_config_path(home)`), so a
project that sets `ui.locale` keeps its value after `/locale` while the original would change it
there. Wanted: `save_locale` writes `getLocaleConfigPath`'s file (the screen's call stays
`config.save_locale(locale)`; the answer's `Config: <path>` then names that file). Not pinned
by a probe of lane t3 (code read); lane t4's probe can pin it.

R-T3-NET-1 (lane t2: `crates/polybius/src/chat_compact.rs`) the compaction request's transport.
Since BRIEF-21 part 2 `chat_client::Endpoint` carries `network: EndpointNetwork` (the configured
stream idle limit, proxy and extra trust roots); every turn, title and WebFetch model request
builds its client with `endpoint.network.client_options(streamed)`. `chat_compact.rs` line ~1310
still builds `Client::new(ClientOptions { idle_timeout: None, .. })`. Wanted: the summary
request's client from `self.endpoint.network.client_options(true)` (the summary is streamed:
the configured idle limit applies; without a configuration all of it is empty and nothing
changes), and, for the original's text on a stall, the transport wrapped in
`chat_client::StallWatch { inner, stalled }` with the failure replaced by
`endpoint.network.stalled_text()` when `stalled` is set (as `chat_agent::run_step` does).

## 2026-12-01 (BRIEF-20 part 1: the screen starts from the loaded configuration)

R-T3-CFG-1 (whoever owns `crates/polybius/src/chat_compact.rs`) the compaction summary request
of a configured model. `EndpointSummaryModel::language_model` builds its provider from
`endpoint.base_url` / `endpoint.api_key` only. Since BRIEF-20 `chat_client::Endpoint` also
carries the user's declared `headers` and the model's `reasoning` rule. Wanted, as every turn
request now does (`chat_agent::run_step`): `headers: self.endpoint.provider_headers()` in the
`OpenAICompatibleProviderSettings`, and the transport wrapped by
`self.endpoint.option_map_fetch(fetch, budget)?` with the request's output budget
(`request.max_output_tokens`, else `endpoint.max_output_tokens`, else 32,000), so that the
summary request carries the model's level fields as the original's model port does (pin with a
probe of the original's compaction request for a configured model before changing). For the
screen's own endpoint both are empty: nothing changes there.

R-T2-CFG-2 is DONE on lane t3's side (tell lane t2): `ChatSession::start_mcp_from(config, env)`
calls `McpServers::from_config`, `chat::open_start_store` calls
`chat_store::configured_session_db_path(&config, home_known)`. The wrapper `McpServers::load` is
still used by `ChatSession::start_mcp(home, env)` (the MCP tests in approval.rs) and by
`McpLaunch::start` when no configuration was given; `chat_store::session_db_path` has no caller
in lane t3's files any more.

## 2026-12-01 (BRIEF-17: custom agent profiles)

R-PROF-1 (lane t4: `crates/zc-adapters/src/config`, `crates/polybius/src/chat_config.rs`) a
profile's model is `provider/model` (`thoughtLevel` adds a reasoning level). The screen sends
the model id to its one endpoint and ignores the provider and the level. To resolve them as the
original does (`resolveSubagentSelection` with the registry's `resolveEffectiveModelSelection`,
then a model factory per provider) lane t3 needs from the loaded configuration: (a) a resolver
`fn(ModelSelection) -> EffectiveModelSelectionResult` (zc-shared types: the selection or its
issue, `provider-not-found`, `model-not-found`, `reasoning-level-missing`, ...); (b) for a
resolved selection, the endpoint (base URL, key, API format) and the request model id, so that
a child can run on another provider than its parent; (c) the parent session's own selection
(`provider/model`) instead of the screen's fixed provider id `polybius`. Also (d) the resolved
`storage.dir` (the screen reads profiles under `ZCODE_STORAGE_DIR` or `~/.zcodium` now, the
original under the configuration's `storage.dir`). zc-core
`runtime::helpers::subagent_selection::resolve_subagent_selection` already takes the resolver.

R-PROF-2 (coordinator, optional) the CLI's profile loader (`bootstrap/src/subagents.ts`
`loadZCodeAgentProfiles`, `runtime-subagents/index.ts`) is ported into lane t3's
`crates/zc-core/src/subagent/profile.rs` (`load_zcode_agent_profiles`), because polybius does not
depend on zc-bootstrap and `crates/zc-bootstrap/src/subagents.rs` (a one-line skeleton) is not
lane t3's file. When that file is given to a lane, the loader belongs there; the pinned test is
`subagent::profile::tests::the_loader_reads_the_directories_the_original_reads`
(lanes/t3/profile_probe.ts `L.*`).

## 2026-12-01 (BRIEF-15: MCP on the screen)

R-MCP-1 (lane t2: zc-core `mcp/index.rs` and/or zc-adapters `mcp/index.rs`) the executor's
timeout of an MCP call must win its race with the adapter's request timeout. Measured: a stdio
stand-in with server `timeoutMs: 1200`, a tool that answers after 3 s, called through the
screen's turn loop: the model reads `MCP error -32001: Request timed out` (8 of 8 runs so far:
`ZC_LANE=t3 ./x test -p polybius --test approval mcp:: -- --include-ignored`), the original
reads `Tool execution timed out after 1200ms` and the server gets `notifications/cancelled`
with reason `Error: Tool execution timed out after 1200ms` (lanes/t2/mcp_probe.ts T2 with
2000 ms). Cause as read: zc-core schedules its timer on `call.clock.schedule` (a timer thread,
woken late by a few ms) right before `port.call_tool`, which waits on its own deadline of the
same length with a condvar; the adapter's comment says the executor fires first, the run says
otherwise. One way: a deadline token (`CancelToken::with_deadline`) whose `is_cancelled` reads
the clock, so that the adapter, at its own deadline, sees the executor's reason first; or the
adapter checks the call's token before it reports its own timeout. The test that pins the
original's text is in place and ignored:
`crates/polybius/tests/approval.rs mcp::a_call_that_outlives_its_timeout_reads_the_executors_text`
(remove its `#[ignore]` when this is done).

2026-12-01 (BRIEF-14): R23 (Bash perf), R24 (`rewind_with_notice`) and R28 (stored auto-compact
setting) are built by lane t2 and CALLED by the screen (lanes/t3/STATUS.md BRIEF-14 and R27).
Nothing open from this brief.

R28 (lane t2, chat_store.rs, 2026-12-01, the user's R27 order): the project's automatic
compaction setting in `local_setting`, beside the mode. Wanted:
`ScreenStore::project_auto_compact(&self, directory: &str) -> Option<String>` and
`ScreenStore::save_project_auto_compact(&self, directory: &str, value: &str)` (best effort, as
`save_project_mode`; `value` is `75`, `80`, `90`, `95` or `off`, the screen parses it with
`chat_compact::parse_auto_compact`; a row of its own, for example scope project, namespace
`compaction`, key `autoCompact`, `{"value": "90"}`). The screen will call the setter from
`/autocompact <value>` when saving is on and the getter at start when neither `--auto-compact`
nor `POLYBIUS_AUTO_COMPACT` is given (`chat::apply_start_auto_compact`). Until then the
command's setting lasts for the run and says so ("Kept for this run.").

R21: DONE on the screen (BRIEF-12 part 1): both places now call `TurnRecorder::subagent_message`
with the response's ids; tested on scratch databases (lanes/t3/STATUS.md BRIEF-12).

R23 (lane t2, Bash handlers in chat_tools_exec.rs, 2026-12-01, BRIEF-12 part 2): Bash's
`performance` result field. The original's call runner puts `performance: perf` on every
successful result (call-runner.ts ~600-635, `mergeToolExecutionTelemetry(readToolExecutionTelemetry
(output), { permissionWaitMs, totalMs })`); for a command its `detail` is `{ kind: "command",
command: { exitCode } }`, which lane t2's store reads as the usage rows' `exit_code`
(`ToolResultFields::perf`). Please return it from the Bash handler path in the shape the
original's `readToolExecutionTelemetry` produces (pin with a probe), so that the screen can hand
it to `tool_settled_with` beside its own fields (`chat_tools::ToolOutcome`, lane t3). Until then
the store keeps taking `output.exitCode`.

R24 (lane t2, chat_store.rs, low): `TurnRecorder::rewind` returns only the answer; the screen
reads the saved rewind notice back with `store.load` to put it into the live conversation. A
return of the notice body beside the answer (for example `Result<(String, Option<String>),
String>`) would spare that second read. Also: forks are not in `/resume`'s list
(`list_sessions` asks for roots only); the original's session selection shows `fork of <id>`
rows, so its listing may include forks: please pin.

R21 (lane t2, chat_store.rs, 2026-12-01, BRIEF-10 part 1): a subagent's response
(RespondToCoordinator) is not saved. The screen reaches the recorder in two places and both write
nothing today: (a) mid-turn, `TurnRecorder::reminder(facts, "subagent_message", body)` from the
turn loop (the `_ => Ok(())` arm; `body` is `format_incoming_message(block,
SubagentReplySteer)`); (b) idle, a turn whose input is `chat_agent::TurnInput::SubagentMessage`
(the Saver writes no input row for it, so its reply is saved without the message before it and a
reopened session sends two assistant messages in a row there). The original
(`persistSubagentMessageCommand`) writes a synthetic user notice of source `subagent_message`,
visibility model-only, text = the `<subagent-message>` block, metadata `{ inputPresentation:
"subagent_reply_steer" | "subagent_reply", subagentMessage: { responseId, agentId, agentType,
childSessionId, childToolCallId, parentToolCallId? } }`. Wanted: a recorder call for it (the
screen can pass the block and those ids: `zc_core::subagent::coordinator_response::
EnqueueSubagentMessageInput` holds them) and a `RestoredItem` for the idle form, which the screen
would restore as `chat_state::Item::SubagentMessage`. Rows not pinned yet (no probe of the
original's rows for this source).

R-STORE-1 (lane t2, chat_store.rs, 2026-12-01, BRIEF-7): R-AGENT-2 below is still open on the
store side: `TurnRecorder::reminder` drops source `agent_listing_delta` (the `_ => Ok(())`
arm), so the structured delta is not saved. The screen now rebuilds it on reopen
(`chat::restore_agent_listing`), exact only while the built-in agent types stay the same.
Wanted: save the reminder with its structured delta as the original persists it, and return
it from `load` (a `RestoredPart::Reminder` of that source plus the delta), so that the screen
can trust the saved delta. Also: R15 F's example `(Plan, true)` after `/mode plan` is not what
the original writes; lanes/t3/session_mode_probe.ts gives `{"mode":"build","planEnabled":true}`
(nothing in chat_store.rs to change; only the request text was off).

R-AGENT-2 (lane t2, saved sessions, 2026-12-01): the agent listing is a first-step reminder of
source `agent_listing_delta` (in the reply's parts like the other reminders), and the session
keeps its structured delta in `ChatSession::agent_listing` (`record_agent_listing`). A saved
session must store those deltas and restore them, so that a resumed session does not list the
agent types again (the original trusts only the structured delta, never the text). Children
(`ChatSession::child`) are not saved in stage 1.

R-AGENT-1 (coordinator, before Agent stage 1; 2026-12-01): a new file
`crates/polybius/src/chat_subagent.rs` (the screen's SubagentPort: launch, run, the registry's
`local_agent` task, the result output) with `pub mod chat_subagent;` in lib.rs and the path on
guard-manifest/lanes/t3.files. Design: lanes/t3/STATUS.md "BRIEF-5 part 3".

1. DONE by lanes/t3/API.md (coordinator: lanes/t1/API.md sections 4 to 6 may point there). The
   permission seam changed in stage 1: `ToolPermissionAnswer::Ask(PermissionAsk)`,
   `ApprovalPrompter::ask(&self, request, ask, cancel)`, the screen's prompter
   `chat_approval::ScreenPrompter`, `chat_view::BottomPanel` rows `PanelRow { text, role, height }`.
2. Lane t2: when `tool/executor/bash_result_display.rs` is ported, the Bash branch of
   `tool/executor/result_display.rs::create_tool_result_display` (lane t3) should call it; until
   then it answers `None` for Bash (the terminal UI draws only file diffs, so the screen does not
   change).
3. Coordinator, `crates/polybius/src/main.rs` (repair 5 of lane t3's brief): the version line
   still reads `polybius X (Rust port of ZCodium: foundations and the interim chat screen)` and the
   module text calls `polybius chat` "the interim chat screen, a direct conversation with one
   model". Proposed: `polybius X (Rust port of ZCodium: the chat screen with ZCodium's agent loop
   and tools)` and "the chat screen: ZCodium's agent loop and tools over the OpenAI
   chat-completions wire format (see `chat.rs`)". The usage text, `/system`, `--check`, the empty
   screen and the sidebar are fixed in lane t3's files (the home file is "instructions", sent as
   the user's default instructions; `--system` is the custom system prompt).
5. Lane t2 (2026-11-30): two zc-core tests of lane t2's files fail against lane t2's own newer
   parser, which now reads `rm -fr ~` / `cd x && rm -rf y` as the original does:
   `tool::handlers::bash::tests::guarded_mode_asks_for_dangerous_commands` (expects
   `safety.bash.unread-command`, gets `safety.bash.remove-critical-path`) and
   `tool::handlers::guarded::command::tests::commands_beyond_the_simple_subset_are_unsupported_for_now`
   (expects `Unsupported`, gets `Matched remove-critical-path 0..14`). Lane t3 updated its own
   expectation in `chat_tools::tests::the_four_modes_decide_as_the_original` to the original's
   rule.
4. Lane t2's R1 and R2 (lanes/t2/REQUESTS.md) are done in `chat_tools.rs`: a handler result that
   arrives after the cancel is the entry's cancellation message (error result); `is_error_output`
   has the original's Bash branch (probe lanes/t3/tool_result_error_probe.ts, 15 rows). R3 was
   done in the first block (`outputPreview.text`).
6. Coordinator (2026-12-01, optional), `crates/zc-contracts/src/skills/index.rs`: in
   `SkillMetadata` declare `plugin_id` before `plugin_name`. The original's adapter builds the
   object as `...(root.pluginId ? { pluginId } : {}), pluginName, qualifiedName`, so its JSON
   carries `pluginId` first (lanes/t3/skill_probe.ts, `plugin namespaced` line); the port's
   serialization puts `pluginName` first. Only key order; no model-visible text uses it. The test
   `skills::index::tests::a_plugin_root_is_named_as_the_original_names_it` compares that case by
   value until then.
7. Coordinator (2026-12-01, optional): four copies of an ICU `localeCompare` approximation exist.
   zc-shared plugin_store_ordering.rs already has the same punctuation order as the pinned
   table (lanes/t3/skill_order_probe.ts); runtime_env.rs knows only `_`, which is complete for
   environment variable names; lane t3's zc-adapters skills/index.rs and zc-core
   context/sections/skills.rs now carry the pinned 95-character table (they ordered punctuation
   by code point before: `a-b` before `a_b`, `a.b` before `a:b`, both opposite to ICU). One
   shared helper in zc-shared would replace the copies; no behaviour depends on it.
8. Coordinator (2026-12-01, optional), `crates/zc-bootstrap/src/zcode_protocol/interaction_broker.rs`
   (not lane t3's): the plan approval of the protocol broker (`createExitPlanModeApprovalQuestion`,
   `planApprovalResponseToBrokerResult`, `normalizePlanApprovalAnswer`, `normalizeAnswerValue`)
   is ported in `polybius::chat_approval` for the screen's plan review. When the broker file is
   ported, these four belong there and the screen should call them; the pinned cases are in
   `chat_approval::tests::the_plan_review_answers_as_the_original_broker`
   (lanes/t3/plan_review_probe.ts).
