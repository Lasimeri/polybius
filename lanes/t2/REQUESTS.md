# Lane t2 requests (files lane t2 does not own)

## 2026-12-02 (sixteenth brief: the compaction request of a configured model, cleanup)

### R-T3-CFG-1 answered; R-T2-CMP-1 (lane t3: `crates/polybius/src/chat_agent.rs`) the summary's model limit
DONE in `chat_compact.rs` (`EndpointSummaryModel`): a configured model's summary request (streamed
and its fallback) carries `endpoint.provider_headers()` and goes through
`endpoint.option_map_fetch(fetch, budget)` with budget = the request's `max_output_tokens`
(else the declared max, else 32,000); the SDK's `max_tokens` is NOT sent for a configured
model, because the original's adapter never hands `maxOutputTokens` to the SDK
(`adapters/src/model/runner-options.ts` passes only temperature and topP): the budget reaches
the body through the max-output map only. Pinned by `lanes/t2/compact_configured_probe.ts`
(printout `lanes/t2/scratch/compact-cfg-out/1796192271160.txt`, 13 requests). The screen's own
endpoint is unchanged (test `the_screens_own_summary_request_is_unchanged`, pinned before the change).

One piece is in lane t3's file. The original's summary budget is
`min(model max, 20,000)` (`capCompactSummaryMaxOutputTokens`): for a configured model with
`maxOutputTokens.max` 4096 the original's summary request carries `max_completion_tokens` 4096
(probe req3). The screen builds the job with `max_output: spec.sampling.max_tokens`
(`chat_agent.rs`, `CompactJob { .. }` in the compaction function), so without `--max-tokens` a
4096-token model gets a 20,000 budget. Wanted, one line:
`max_output: spec.sampling.max_tokens.or(spec.endpoint.max_output_tokens),`
(the user's `--max-tokens` wins over the declared maximum, as in `step_max_output_tokens`, answer 1).
For the screen's own endpoint `max_output_tokens` is `None`: nothing changes there. The test
`a_configured_models_summary_request_carries_its_headers_and_levels` already runs the whole
`compact()` with that value (64000 -> `max_completion_tokens` 20000, probe req7).

### Part 2: the wrappers
- `chat_store::session_db_path` is REMOVED (no caller outside chat_store.rs's own tests).
- `McpServers::load` is KEPT: its caller is lane t3's `chat_session.rs` (`McpLaunch::start`, the
  arm `None => (McpServers::load(self.home.as_deref(), directory), false)`), reached through
  `McpLaunch::new` / `ChatSession::start_mcp(home, env)`, which approval.rs's MCP tests call
  with a scratch home. It can go once `start_mcp` builds a `ScreenConfig` (as `start_mcp_from`
  does) or the tests call `start_mcp_from`.

### R-T2-HOME-1 (lane t3: `crates/polybius/src/chat.rs`) the configuration's home is `os.homedir()`'s
Pinned by `lanes/t2/homedir_fallback_probe.ts` (printout
`lanes/t2/scratch/homedir-out/1796207980874.txt`): the original's user file is
`join(os.homedir(), ".zcodium/cli", "config.json")`; with HOME unset, bun and node both give the
passwd entry's directory. `run` loads the configuration with
`chat_home::home_dir().map(..).unwrap_or_default()` (HOME only), so with HOME unset or empty it
loads with an EMPTY home: the user file `/.zcodium/cli/config.json`, the personal provider file
under `/.zcodium/v2` and the default database `/.zcodium/cli/db/db.sqlite`, all under `/`
(`open_start_store` meanwhile says the home is known, `zc_libs::fsx::home_dir()` finding the
passwd entry). Wanted: the configuration's home from `zc_libs::fsx::home_dir()` (the port of
`os.homedir()`: HOME when not empty, else the passwd entry), in `run` and for `McpLaunch`'s
home (`home: chat_home::home_dir()` beside it). Until then `chat_store::configured_session_db_path`
refuses a `~/` database path of a configuration loaded with an empty home (the original's
`uv_os_homedir returned ENOENT` text, so the screen runs unsaved instead of opening a database
under `/`). When even `fsx::home_dir()` is `None`, see R-T2-HOME-2.

### R-T2-HOME-2 (lane t4: `crates/polybius/src/chat_config.rs`) loading with no home at all
With neither HOME nor a passwd entry the original's `os.homedir()` fails
(`A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)`) and its
configuration does not load. `ScreenConfigInputs::home` is a `String`; an empty one names files
under `/` (user file, personal provider file, data directory). Wanted: a way to load without a
home (for example `home: Option<String>`, or a flag) that reads no file under a home and makes
a `~/` path the failure above. Until then `McpServers::load` with no home at all loads nothing
and reports that text as its one diagnostic (file `~/.zcodium/cli/config.json`).

## 2026-12-01 (fifteenth brief: the MCP timeout text, one reader of the configuration)

### R-MCP-1 answered (lane t3: `crates/polybius/tests/approval.rs`)
DONE in lane t2's files (zc-adapters `mcp/timeout.rs`, `mcp/index.rs`). The test
`mcp::a_call_that_outlives_its_timeout_reads_the_executors_text` can lose its `#[ignore]`:
`ZC_LANE=t2 ./x test -p polybius --test approval mcp::a_call_that_outlives_its_timeout_reads_the_executors_text -- --include-ignored`
passed 20 of 20 runs (each run `1 passed`). Nothing else in lane t3's files has to change.

### R-T2-CFG-1 (lane t4: `crates/polybius/src/chat_config.rs`) the file of the project MCP servers
`McpServers::from_config` (chat_mcp.rs) needs the project file whose `mcp` object supplies the
project servers: the LAST loaded project file that has an `mcp` object (the merge keeps that
object whole; pinned by `lanes/t2/config_reader_probe.ts` cases e, f, h:
`lanes/t2/scratch/cfg-out/1796189789565.txt`). It is the "Declared in" row of the O2 question
for a workspace server. `sources().project.path` is the last loaded project file, which is a
different file when a deeper project file has no `mcp` (case e: repo/zcode.json declares `p`,
repo/sub/zcode.json holds only `ui`). Wanted: `ScreenConfig::project_mcp_file(&self) ->
Option<&str>` (or a field beside `sources()`), computed in `ScreenConfig::load` from the same
`discovered.files` the factory merges (`zc_adapters::config::project_config_adapter`), e.g.
`files.iter().rev().find(|f| f.config.get("mcp").is_some_and(Value::is_object)).map(|f| &f.path)`.
Until then chat_mcp asks `load_project_configs` a second time when there are two or more
loaded project files (`chat_mcp::project_mcp_file`); with the accessor that second pass goes.

### R-T2-CFG-2 (lane t3: `chat_session.rs`, `chat.rs`) the calls once the screen holds a `ScreenConfig`
The two wrappers `McpServers::load` and `chat_store::session_db_path` each load a whole
`ScreenConfig` of their own (no environment for MCP; the process environment for the path).
Once the screen holds its `ScreenConfig` (R-CFG-5), call instead:
1. MCP, `chat_session.rs` `McpLaunch::start` (today `McpServers::load(self.home.as_deref(),
   directory)`): `chat_mcp::McpServers::from_config(&config)` with the screen's `ScreenConfig`
   loaded for that same `directory` (load one for the new directory when the session moves to
   another working directory). Then `McpSession::start(servers, &trusted, env, directory,
   version)` as today. Its `diagnostics` are the configuration's `config_mcp_server_invalid`
   and `config_file_invalid` diagnostics, which are also among `config.notices()`: show one of
   the two lists, not both (today's mapping `<file>: <path>: <message>` would repeat them).
2. Session database, `chat.rs` `open_start_store` (today `chat_store::session_db_path(&vars,
   home.as_deref(), cwd)`): `chat_store::configured_session_db_path(&config, home.is_some())`,
   then `ScreenStore::open(&path)` as today. `home_known` false keeps the original's
   `os.homedir()` failure for a `~/` path when no home directory is known.
When both calls are in, tell lane t2: the wrappers go (and with R-T2-CFG-1 the second project
pass of chat_mcp).

Update after the coordinator's decision of 14:35 (settings ids `proj_<63 slug units>~<16 hex>`
for every directory): no test in lane t3's files pins a settings scope id literally. Search:
`proj_` and `scope_id` over crates/polybius/tests and every polybius src file outside lane t2's
list print nothing (only `mcp__proj__` tool names in chat_mcp.rs, lane t2's). agent_loop.rs:4750
selects the mode row by scope, namespace and key only. Lane t3's suites pass unchanged on the
new ids: agent_loop 62 passed, approval 24 passed, 0 failed.

Checked every caller of a project setting outside chat_store.rs: chat.rs (project_mode,
project_auto_compact, save_project_auto_compact), chat_session.rs (save_project_mode,
project_rules, allow_tool_in_project), chat_mcp.rs (trusted_workspace_servers,
trust_workspace_server). Each passes a directory into a ScreenStore method; none builds a project
id itself, so all now reach `chat_store::project_settings_id`. Nothing to change in lane t3's
files. Note for lane t3: crates/polybius/tests/agent_loop.rs:4750 reads the mode row without a
`scope_id` filter (unaffected); `compaction::the_setting_is_stored_for_the_project_and_loaded_at_start`
passes in lane t2's tree but its directories there diverge at slug unit 79, so it does not reach
the long case; covering it there would need a scratch directory with a common slug prefix over
80 units (optional; chat_store's own tests cover it).

## 2026-12-01 (thirteenth brief: MCP stage 1 BUILT; the screen's calls are R26)

### R26 (lane t3: chat_session.rs, chat_agent.rs, chat.rs, chat_view.rs, chat_approval.rs) MCP on
the screen. Everything named exists in `crates/polybius/src/chat_mcp.rs` (+ `chat_store.rs`) and is
tested (`chat_mcp::tests::the_session_starts_asks_calls_and_stops` shows the whole sequence).
1. Start (session creation, `chat::launch` and every `/new` / reopen): 
   `let servers = chat_mcp::McpServers::load(home, &cwd);` (home = `$HOME`; tests: a scratch dir)
   `let trusted = store.map(|s| s.trusted_workspace_servers(&cwd)).unwrap_or_default();`
   `let mcp = chat_mcp::McpSession::start(servers, &trusted, env, &cwd, env!("CARGO_PKG_VERSION"));`
   (`env`: `std::env::vars().collect::<EnvRecord>()`; it returns at once, servers connect on a
   thread). Keep `Option<Arc<McpSession>>` in `ChatSession` (None in tests unless they set one;
   NO test may load the real home). `servers.diagnostics` (invalid declarations): one dim notice
   each, `"<file_path>: <path>: <message>"`.
2. Turn loop, before the first request of every turn: `mcp.wait_ready(&cancel)` (the original's
   first request waits for every server; Escape cancels the wait), then when `mcp.revision()`
   differs from the one last registered: remove the names of `mcp.tool_names()` registered before,
   then `for entry in mcp.tool_entries() { tools.register(entry) }` AFTER the built-in and memory
   tools (O5). The permission gate needs nothing new: the entries declare `permission: "mcp"`,
   risk from the hints, scope network (build: ask, plan: `mode.plan.mcp`, guarded/yolo: allow).
   "Always allow in this project" grants the one tool name (`mcp__<server>__<tool>`), as today.
3. Rows: after an MCP call settles, `tool_settled_with(..., mcp.result_fields(&tool_name,
   output))` (`Some` only for MCP tools; pass `Some(&output)` for a completed call, `None` for a
   failed one): the part's `metadata.display` (`kind: "mcp_tool"`, raw server and tool names) and,
   for a completed call, `serialization` (`truncated`, `originalBytes`, `returnedBytes`,
   `budgetStrategy`). The store now writes `display` on failed parts too. The tool row itself:
   the generic row (the original TUI has no MCP row).
4. Workspace servers (O2): `mcp.questions()` lists the servers waiting for the user's word (status
   `untrusted`, no process). Show one panel per question (like the approval panel): title
   `q.title()` (`Start MCP server <name>?`), rows `q.rows()` (file, command line, directory,
   environment keys, one warning line), options `WorkspaceServerQuestion::OPTIONS` (Start once /
   Always start in this project / Do not start). Answer: `mcp.answer(&q.name, answer,
   store_if_saving)` gives a notice line to show; the server then connects on a thread and its
   tools arrive through step 2 (revision). Show the panel when the screen starts (before the first
   prompt is sent; a prompt typed meanwhile waits for the answer or goes on without those tools,
   your choice) and again after `/new` in another directory.
5. `/mcp [args]`: `mcp.command(args)` (original texts: `MCP servers:\n- <name>: <status> via
   <transport>; <n> tool(s) (<error>)` by name, `MCP server <s>: connected via stdio; 2 tools.`,
   `Unable to connect MCP server nope: MCP server is not configured: nope`, `MCP server is not
   connected: nope`, the usage line, `MCP is not available in this client.` when `features.mcp`
   is false). `connect` blocks until the server answers: run it on a worker thread like
   `/memory`, answer as `NetEvent::Notice`. `connect` of a waiting workspace server starts it once
   (the user named it). Help line: `chat_mcp::MCP_HELP_LINE`; suggest `/mcp` in the command list.
6. Sidebar: a section `MCP` (the original's title) with `mcp.sidebar_lines()` (`SidebarLine {
   text, tone }`, 40 cells; tones Text, Muted, Success, Accent, Danger, Warning = the original's
   palette roles), redrawn when the status may change (the original polls every 5,000 ms).
7. Stop: `mcp.shut_down()` where `stop_background_tasks` / `shut_down` run, on `/new`, on exit
   (stops every server's process tree: SIGINT, 250 ms, SIGTERM, 750 ms, SIGKILL).
8. Tests to add on your side (scratch HOME, scratch db, the stand-in of `chat_mcp::tests` or
   your own sh script beside the test executable; prove by the process table that no server
   process is left): a scripted turn calls `mcp__mine__echo` and the next request carries
   `echo: hi` as the tool result; the tool list of the request ends with the MCP tools after the
   memory tools; a workspace server's panel appears and "Do not start" starts no process;
   `/mcp list` text; Escape during a slow MCP call ends the call with `MCP tool <name> was
   cancelled` and the server receives `notifications/cancelled`.

## 2026-12-01 (thirteenth brief, interrupted by the coordinator's order of 13:55)

### R27 (lane t3: the turn loop's check before a request, `/autocompact`, the option, the stored
setting) automatic compaction by the user's setting: BUILT in `crates/polybius/src/chat_compact.rs`
DEVIATION ordered by the user: replaces the original's threshold formula and D6.1. Nothing old was
removed or changed in signature (`auto_threshold`, `CompactPolicy::decide`, `Decision` stay).
- `AutoCompact { Off, Percent(u8) }` (Copy, Clone, Debug, PartialEq, Eq); `AUTO_COMPACT_DEFAULT =
  Percent(95)`; a new `CompactPolicy` starts with it.
- `parse_auto_compact(text) -> Result<AutoCompact, String>`: `75`, `80`, `90`, `95`, each with an
  optional trailing `%`, and `off`, any letter case, blanks around ignored. Error: `Automatic
  compaction takes 75, 80, 90, 95 (percent of the context window) or off, not "<text>"`.
- `auto_compact_label(setting)`: `95%`, `off`.
- `auto_compact_threshold(window, setting) -> Option<u64>`: None for Off, else `window * p / 100`
  (204,800: 153,600 / 163,840 / 184,320 / 194,560 at 75 / 80 / 90 / 95).
- `CONTEXT_FULL_RESERVE = 1_000`; `context_full_limit(window)` = window - 1,000, at least 1.
- `CompactPolicy::set_auto_compact(setting)`, `auto_compact()`, `reactive_allowed()` (false when
  Off: a server overflow then ends the turn as today without compaction; with a percentage the
  once-per-step `take_reactive_attempt` still applies).
- `CompactPolicy::decide_with_setting(DecideInput) -> ContextDecision::{Fine, CompactDue { tokens,
  threshold }, ContextFull { tokens, window }}` (tokens counted as `decide` counts them):
  - Percent: `CompactDue` when tokens >= min(threshold, context_full_limit(window)) and the breaker
    is closed. The min is my decision: with a small window the percentage lies above the full
    limit (8,192 at 95%: 7,782 > 7,192) and would otherwise never compact before the guard.
    A history too short to compact (the original's `not_enough_messages`) gives `Fine`.
  - `ContextFull` when tokens >= context_full_limit(window) and the setting is Off or the breaker
    is open (3 failed automatic compactions in a row); else `Fine`.
  - The rapid-refill breaker is NOT folded into `CompactDue`: before running a `CompactDue`, check
    `policy.evaluate_rapid_refill().should_block` as the old `Decision::rapid_refill_blocked` did
    (then fail the turn with `rapid_refill_error_text()`).
  - A manual `/compact` never asks this.
- `context_full_text(tokens, window, setting)`: Off: `Context is full (198,900 of 204,800 tokens).
  Automatic compaction is off. Type /compact to summarize the conversation, or /autocompact 95 to
  turn it on.`; a percentage (only reached with the breaker open): `Context is full (23,000 of
  24,000 tokens) and automatic compaction failed 3 times. Type /compact to try again.`
- Subagents: give the child's policy the parent's setting (`set_auto_compact(parent.auto_compact())`).
- R28 addition (store side BUILT in `chat_store.rs`, the calls for lane t3):
  `store.project_auto_compact(directory) -> Option<AutoCompact>` at start and on every new or
  reopened session (as `project_mode`; None = keep `AUTO_COMPACT_DEFAULT` or the option), and
  `store.save_project_auto_compact(directory, setting) -> Result<(), String>` after `/autocompact`
  changed it (an error is a saving failure to show; nothing is written while saving is off).
  Row: scope project, namespace `compaction`, key `autoCompact`, value `{"setting":"95%"}` /
  `{"setting":"off"}`, schema version 1; no counterpart in the original. Missing or malformed:
  None. Test: `chat_store::tests::project_auto_compact_survives_a_reopen_in_its_own_row`.
- Tests: `chat_compact::tests::{auto_compact_settings_parse_and_scale_the_window,
  the_setting_decides_compaction_and_the_guard, the_context_full_line_names_the_way_out}` (windows
  204,800, 24,000, 8,192; all five settings; the guard; the breaker).

## 2026-12-01 (twelfth brief: R23 and R24 BUILT; MCP design in lanes/t2/STATUS.md)

### R23, the call (lane t3: chat_tools.rs `execute`, the turn loop's `tool_settled_with`)
1. Right after `let handled = (entry.handler)(&execution_input, &context);` (same thread, before
   anything else runs a handler there), for EVERY call:
   `let handler_perf = chat_tools_exec::take_handler_telemetry(&context.tool_call_id);`
   (Some only for a Bash call whose handler succeeded; each call empties the slot).
2. On a successful result: `perf: chat_tools_exec::tool_performance(handler_perf.as_ref(),
   permission_wait_ms, total_ms)` into `ToolResultFields` (`permission_wait_ms`: the permission
   step's wait in ms when the call was asked, else None; `total_ms`: from the registry lookup to
   the end of the result). A failed result carries no performance (the original sets it on the
   success path only). The store reads `detail.command.exitCode` from it.

### R24, the call (lane t3: chat.rs `checkpoint_command`)
`RewindRequest::Apply(target) => recorder.rewind_with_notice(&facts, target.as_deref())` gives
`RewindAnswer { text, notice }`; put `notice` (Some only when it rewound) into the conversation
as `take_rewind_notice` does now, without `store.load`. `rewind` stays (returns `.text`).
`/resume` and forks: the original lists roots only (lanes/t2/resume_list_probe.ts); nothing to
change.

### R25 (coordinator), MCP: decisions O1 to O8 in lanes/t2/STATUS.md "Brief 12 part 2" D9; for a
first stage: a new file `crates/polybius/src/chat_mcp.rs` (`pub mod chat_mcp;` in lib.rs) and the
ownership of the D8 files (today all on lane t3's manifest).

## 2026-12-01 (eleventh brief: the compact call and its rows BUILT; R23b part B)

### R23b, part B (lane t3: chat_agent.rs `compact`, chat.rs, chat_state.rs, chat_session.rs)
Everything named here exists in `crate::chat_compact` / `crate::chat_store` and is tested
(lanes/t2/STATUS.md "Brief 11"). Fill `chat_agent::compact(CompactCall) -> CompactOutcome` with
ONE call of `chat_compact::compact(job, &mut model, rows, &mut progress, &cancel)`.
1. What `CompactCall` must carry in addition (from the turn loop / `chat::compact_command`):
   the `TurnSpec` (endpoint, model, sampling, tools, fetch, cancel, tx, turn), the count of
   context-prefix messages at the head of `history` (`chat::turn_prefix(..).len()`), the phase
   (`Some(CompactPhase::MidTurn)` for a check after the turn's first request, else `None`),
   the endpoint's error message for `Reactive`, and the turn's `TurnRecorder` with its
   `SessionFacts` when the screen saves (the `Saver`'s recorder).
2. The job: `CompactJob { trigger: Manual | Auto | Reactive (zc_contracts CompactTrigger),
   phase, instructions, messages: history, prefix_len, threshold: Some(chat_compact::
   auto_threshold(Some(window), --max-tokens)), max_output: --max-tokens, overflow: the error
   message (Reactive), reminders: CompactReminders { agent_listing: Some((&delta, &body)) when
   the tools offer Agent (the WHOLE listing as an initial delta, as a fresh session announces
   it; body without tags), plan_file: the approved plan file reminder body if plan mode
   approved one, read_file_state: Some(&session read-file state map) } }`.
3. The model: `chat_compact::EndpointSummaryModel { endpoint, model, sampling, tools:
   spec.tools.tool_set(), fetch: spec.fetch.clone() }` (streamed, one non-streamed retry,
   output limit min(20,000, --max-tokens), the turn's tools, requests shaped by
   `normalize_reasoning_history`). Tests pass a stand-in `CompactSummaryModel<ModelMessage>`
   (pattern: `chat_store::tests::Scripted`).
4. Rows: `Some(CompactRows { recorder, facts })`, else `None`. A `/compact` command turn:
   `recorder.compact_command(&facts, line)` first (session row when it is the first input,
   title = the command, probe D1; no message for the command), at its end `turn_ended
   (Completed)` after "Compacted" or the skip, `compact_command_failed()` then
   `turn_ended(Failed("Compact failed"))` after a failure, `turn_ended(Interrupted)` after
   Escape. Automatic/reactive: inside the running turn's recorder, nothing else to call.
5. Progress: `progress(&CompactTimelinePayload)` is called at every status (started, retrying
   n/3, completed, skipped, failed, interrupted); post it so `Item::Compaction` and the status
   row follow it (`separator_row(payload.status, payload.attempt, payload.max_attempts, ..)`;
   `COMPACTING_STATUS` while started/retrying).
6. Outcomes to add: `Ok(Compacted { display_text, skipped, history, boundary,
   true_post_compact_tokens, notice })` -> history = prefix + `history` (it holds NO prefix:
   summary, kept round, reminders); `policy.record_success()`; the meter =
   `true_post_compact_tokens` and `last_answer = None` until the next answer; a manual command
   answers `display_text` ("Compacted" / "Context is up to date; no compression needed").
   `Err(CompactFailure { error: Failed(e), notice })`: `policy.record_failure()`, the row reads
   failed with `e.message()`; manual answers "Compact failed"; auto/reactive go on with the old
   history. `Err(.. Cancelled(reason))`: no failure count; the turn ends as interrupted. Show
   `notice` once when present (saving stopped).
7. Reactive: after `Ok`, send the SAME request again with the new history; a second overflow in
   the step fails the turn with `MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE` (probe C2/C3).
8. Reopen: `LoadedSession::compactions` (`RestoredCompaction { item_index, status, trigger,
   attempt, max_attempts, reason, true_post_compact_token_count, summary }`; `items` holds the
   conversation WITHOUT the compaction rows). Draw `Item::Compaction` before
   `items[item_index]` for each. The model gets, from the LAST one with `summary: Some(s)`:
   user message `s.content`, then the messages of `s.kept` (items as usual), then each
   `s.reminders` `(source, body)` as `ReminderPart { source, body }.message()`, then the items
   from `item_index` on; nothing before. `/rewind` to a checkpoint before the boundary now
   answers "... Workspace files were restored; conversation history stayed at the compacted
   context." (strategy file_only, nothing to change on the screen).
9. Expected tests (scripted provider, scratch database, `ChatSession` memory off): a manual
   `/compact` (rows as `chat_store::tests::a_manual_compaction_is_written_and_reopened_as_the_
   original`, answer "Compacted", next request = prefix + summary + listing reminder + prompt);
   an automatic compaction at the threshold before a turn (usage 970,000 + 7 with
   `--context-window 1000000`, or 170,800 for 204,800) and one in the middle of a turn
   (phase mid_turn, the kept round = the step's tool call and result); the overflow retry
   (llama.cpp's 400 text, then the same request answered); a reopened compacted session (the
   request after reopen starts at the summary); three failed attempts in a row (rows retrying
   2/3, 3/3, failed; the turn answers anyway; failure count 1); Escape during a compaction
   (interrupted row, turn interrupted).

## 2026-12-01 (tenth brief: compaction stage 1, parts 1 and 2a BUILT; R23b part A callable now)

### R23b, part A (lane t3: chat.rs, chat_agent.rs, chat_view.rs, main/option parsing) what exists
Everything named is in `crate::chat_compact` and tested (lanes/t2/STATUS.md "Brief 10").
Part B (the `compact(...)` call, rows, reopen) follows when lane t2 builds the host and store side.
1. Option (D6.1): `--context-window N` and `POLYBIUS_CONTEXT_WINDOW=N`, parsed by
   `chat_compact::parse_context_window_option(text) -> Result<u64, String>` (decimal digits,
   > 0; the Err text is the message to print). The window for every check:
   `chat_compact::context_window(option, Conversation::context_window())` (option, else n_ctx,
   else 200,000). Test: "0", "+5", "8k" refused; "8192" -> 8192.
2. Commands: in chat.rs, before the prompt path, `chat_compact::parse_compact_command(line)`:
   `None` = a normal prompt; `Some(instructions)` = a `/compact` command turn (also `/compress`,
   `/COMPACT`, "/compact\tfoo"; "/compactx" stays a prompt). Queued like a prompt while a turn
   runs. Input history records the line (`records_slash_command`), no message row (probe A3).
3. Check before every model request (turn_loop): one `chat_compact::CompactPolicy` per
   `ChatSession` (failures persist across turns), `policy.begin_turn()` at turn start, then
   `policy.decide(DecideInput { history: &request_messages, window, max_output: --max-tokens,
   last_answer: Some(LastAnswerUsage { message_index, input_tokens, output_tokens, total_tokens })
   of the newest answer in that history whose usage the endpoint reported })`; after a
   compaction pass `last_answer: None` until the next answer (the original clears kept usage).
   `Decision.rapid_refill_blocked` -> fail the turn with `chat_compact::rapid_refill_error_text()`.
   `Decision.compact` -> compaction (part B); then `policy.record_success()` or, unless cancelled,
   `policy.record_failure()` (the turn goes on with the old history). After each finished tool
   batch `policy.tool_batch_done()`.
4. Overflow: a failed request whose message `chat_compact::is_context_overflow(&message)` accepts
   and `policy.take_reactive_attempt()` returns true -> reactive compaction (part B), then the
   same request again; a second overflow in that step fails the turn with
   `zc_core::runtime::methods::compact_active_helpers::MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE`
   ("Model request exceeded the provider context window.", probe C3).
5. Screen texts: `chat_compact::COMPACTING_STATUS`, `COMPACTED_STATUS`, `COMPACT_FAILED_STATUS`
   on the status row; the separator row `chat_compact::separator_row(status, attempt,
   max_attempts, command, content_width)` (failed/interrupted end with " | Ctrl-R to retry
   /compact"; D6.6: Ctrl-R re-sends that command). Test: width 80 completed = 27 dashes,
   " Context compressed ", 27 dashes.

## 2026-12-01 (sixth brief: compaction DESIGN only; nothing to build before the coordinator answers)

### R23a (coordinator) ownership for the compaction port
zc-core `crates/zc-core/src/compact/{policy,manual,prompt,rounds,index}.rs` (one-line skeletons in
the t1 and t3 lists) and zc-tui `crates/zc-tui/src/app_compact_timeline.rs` (t3 list): move to lane
t2, or lane t3 ports them (decision D6.8 in lanes/t2/STATUS.md).

### R23b (lane t3: chat.rs, chat_agent.rs, chat_state.rs, chat_parts.rs, chat_view.rs, chat_session.rs)
The screen's calls, once the coordinator accepts the design (STATUS.md "Brief 6", pinned by
lanes/t2/compact_probe.ts):
1. chat.rs: `/compact [instructions]` and `/compress` through `chat_compact::parse_compact_command`;
   a command turn (`chat_agent::run_compact_turn`), queued like a prompt while a turn runs.
2. chat_agent::turn_loop: before every model request `CompactPolicy::decide` (window
   `Conversation::context_window`, `--max-tokens`, the last answer's input + output tokens); on
   `compact` run `chat_compact::compact` and continue with its history; on a request error that
   `chat_compact::is_context_overflow` accepts, once per model step, a reactive compaction and the
   same request again; `tool_batch_done` after each finished tool batch (rapid-refill breaker).
3. chat_state.rs: `Item::Compaction` (the separator row; `history_messages` starts at the last
   completed one with its messages); chat_parts.rs: a mid-turn marker in `PartList` so
   `model_messages` starts there; reset the reminder history and the read-file state.
4. chat_view.rs: the separator row (`chat_compact::separator_row`), status texts "Compressing
   context...", "Conversation compacted.", "Context compression failed.", the meter =
   truePostCompactTokenCount until the next answer.
5. Children run through the same loop (no `/compact` for a child).

## 2026-12-01 (ninth brief, part 2 BUILT: R22 for the screen; R21 of lane t3 answered)

### R22 (lane t3: chat_agent.rs, chat.rs, chat_session.rs) checkpoints, /rewind, /fork
All in `crate::chat_store`, tested on scratch roots (lanes/t2/STATUS.md "Brief 9, part 2 build").
Snapshots go to `store.artifact_root()` = `session_artifact_root(db path)` (`~/.zcodium/cli/
artifacts` for the default database; D9.1) and are never deleted (D9.2).
1. Taking: right after `recorder.tool_settled(id, &result)` (or `tool_settled_with`) of every
   call: `recorder.workspace_checkpoint(&result)` (returns `Some(checkpoint id)` only for a
   successful Write or Edit result; nothing for others). Screen: nothing drawn.
2. `/rewind` without argument: the original TUI opens a selection "Rewind To Checkpoint" of
   `store.list_checkpoints(&session_id, 50)` (newest first; primary = `preview` or "message
   <short id>", meta "1 file | <time>", command `/rewind <checkpointId>`; empty: "No workspace
   checkpoints are available yet."). Until a selection panel exists, a notice listing them, or
   `store.rewind_status(&session_id)` ("Latest checkpoint: <id> (1 file). Run /rewind latest to
   restore workspace files from it." / "No workspace checkpoint is available yet.").
3. `/rewind latest` and `/rewind <id>`: a control turn: `let mut recorder =
   store.begin_turn(&session_id); let answer = recorder.rewind(&facts, target)` (`None` for
   `latest`); `recorder.turn_ended(TurnOutcome::Completed)`; record the input history (`Prompt`,
   as today); show `answer` (`Err(message)`: a file write failed; show it). Answers: "Rewound
   workspace to checkpoint <id>: restored 1 file." plus " Refused <path>: the file changed after
   the checkpoint." per refused file (D9.3); "Checkpoint <id> was not found." The model reads the
   rewind notice saved in the session (load it into the conversation as the other reminders).
4. `/fork` without argument: selection "Fork From Checkpoint" as 2. `/fork <id>` / `/fork latest`:
   `store.fork_from_checkpoint(&facts, target)` -> `ForkAnswer { session_id, text, files }`; show
   `text`, then switch the screen to `session_id` as `/resume` does (`store.load`), as the
   original's `forkApp`. `Err(text)`: show it, stay. Test (agent_loop.rs, scratch root): a Write
   turn, then `/rewind latest` removes the created file; after a hand edit, it refuses.
5. D9.2 display (later): `store.snapshot_usage(Some(&session_id))` / `snapshot_usage(None)` ->
   `SnapshotUsage { count, bytes }`, read only.

### Answer to lanes/t3/REQUESTS.md R21 (subagent responses): BUILT
`recorder.subagent_message(&facts, &block, &SubagentMessageIds { response_id, agent_id,
agent_type, child_session_id, child_tool_call_id, parent_tool_call_id }, mid_turn)`: mid-turn
(today's `reminder(facts, "subagent_message", body)` place) with `true`; the idle turn whose
input is `TurnInput::SubagentMessage` with `false`, in place of a prompt (it becomes the next
step's parent). On reopen the idle one is a `RestoredItem::Reply` whose FIRST part is
`RestoredPart::Reminder { source: "subagent_message", body }` (restore it as
`Item::SubagentMessage`); the mid-turn one a Reminder inside the reply. If you prefer a
`RestoredItem::SubagentMessage` variant, say so: adding it breaks your exhaustive match in
chat_state.rs, so it must land together with your arm.

## 2026-12-01 (ninth brief: part 1 BUILT, calls R20 8.-9.; part 2 waits for D9.1-D9.4)

### R20, continued (lane t3: chat_agent.rs, chat_session.rs, chat.rs)
Everything named exists in `crate::chat_store` and is tested on scratch databases (lanes/t2/STATUS.md
"Brief 9, part 1").
8. R17b, the screen side (with lane t3's R17b on `ToolExecutionResult`). Where a call settles
   (today `recorder.tool_settled(id, &result)`): `recorder.tool_settled_with(id, &result,
   &ToolResultFields { serialization, display, read_file_state, perf })`, each `Option<Value>` in the
   original's shape (STATUS names them); `tool_settled` stays for results without them. On resume:
   `loaded.read_file_states()` (oldest first) into the session's read-file state, and
   `RestoredTool::display` for a reopened diff box. `RestoredPart::Tool` now holds a
   `Box<RestoredTool>` (field access unchanged). Screen: a reopened session shows the diff boxes and
   an Edit right after resume needs no fresh Read. Test (agent_loop.rs): a Write turn, reopen, the
   restored tool's `read_file_state.path` is the written file.
9. Queued prompts. When a prompt is queued behind a running turn: `let id =
   store.admit_queued_prompt(&session_id, recorder.turn_id(), &text)` (keep `id` with the queued
   item). When it becomes the next turn: `recorder.queued_prompt(&facts, &text, &id)` in place of
   `user_prompt`. When the user takes it back into the input box or removes it:
   `store.settle_queued_prompt(&session_id, &id, QueuedPromptEnd::UserRemoved)`; dropped because
   the running turn was cancelled or failed: `TurnCancelled` / `TurnFailed`. Rows left admitted at
   exit are discarded by the next `load` (nothing to call). Screen: nothing new. Test: queue one
   prompt during a scripted turn; after it ran, `session_input` has one row
   `sendText|queue|promoted` whose `promoted_message_id` is the second prompt's message.

## 2026-12-01 (eighth brief: pieces 1, 2, 3, 5 BUILT; the calls are R20 4.-7., R21)

### R20, continued (lane t3: chat.rs, chat_agent.rs, chat_session.rs, chat_subagent.rs)
Everything named exists in `crate::chat_store` / `crate::chat_tools_exec` and is tested on scratch
databases (chat_store tests listed in lanes/t2/STATUS.md "Brief 8").
4. Notice ledger. Wherever the session's `ExecPorts` gets its wake (chat.rs:106), and again when
   the session id changes (`/new`, resume): `exec.set_background_task_notice_admission(
   store.notice_admission(&session_id))`. Nothing else changes: `task_notice` and
   `reminder("task_notification", ..)` keep their signatures and now write the bare text,
   `originMeta`, the launching turn's anchor and the promotion; `ScreenStore::load` sweeps rows left
   admitted. Screen: nothing new. Test (agent_loop.rs, scratch store): a background Bash ends while
   idle; `session_input` has one row `backgroundNotification|queue|promoted` whose
   `promoted_message_id` is the notice message, and that message's `metadata.originMeta` is
   `{"backgroundSource":"bash","title":"<description>","workId":"<task id>"}`.
5. Generated title. Right after `recorder.user_prompt(..)`: `if let Some(seed) =
   recorder.take_title_seed() { thread::spawn(move || store.generate_session_title(&seed, ask)) }`
   (do not wait for it; the turn goes on). `ask(&TitleRequest) -> Result<TitleAnswer, String>`: one
   non-streamed chat completion at the screen's endpoint with `request.model_id`, the two
   `request.messages` WITH their roles (system, user: `EndpointModel::generate_text` sends every
   message as a user message, so it cannot be used as is), no tools, max tokens
   `min(request.max_output_tokens, --max-tokens)`, cancelled after `request.timeout_ms`; the answer's
   text, finish reason, tool-call count and usage. A transport error is `Err(message)`. Screen:
   nothing drawn; `/resume` lists the generated title. Test: a scripted provider that answers
   `{"title":"Probe generated title"}` to a request whose first message is
   `SESSION_TITLE_SYSTEM_PROMPT`; after the turn, `list_sessions` gives that title, and a prompt
   under 10 code points asks nothing.
6. Subagent child session (chat_subagent.rs). At the child's start:
   `store.begin_child_session(&child_facts, &parent_session_id, &format!("zcode-{agent_type}"),
   &prompt)` (child_facts.session_id = `ScreenStore::child_session_id(agent_id)`, the id lane t3
   already makes). The child's turn: `let mut recorder = store.begin_turn(&child_id)` and the same
   recorder calls as a main turn (user_prompt, steps, tools, turn_ended). SendMessage to an agent not
   running in this run: `store.load_child(&parent_session_id, &agent_id)` gives the child's saved
   conversation (`LoadedSession.items`), then `begin_child_session` (writes nothing again) and its
   turns as above. `store.child_sessions(parent)` lists a parent's children. Screen: nothing new.
   Test: a foreground Agent call in agent_loop.rs; the scratch db has a `subagent_child` row whose
   parent is the session, messages with agent `zcode-general-purpose`, a model usage row with query
   source `subagent`.
7. Project mode (coordinator decision of brief 8). At start, when none of `--mode`, `--yolo`,
   `POLYBIUS_MODE` was given: `store.project_mode(&cwd)` is the start mode. After every mode change
   (F5, `/mode`, `/yolo`, entering and leaving plan): `store.save_project_mode(&start_directory,
   mode)` with the mode the session is now in. Screen: the screen opens in the project's last mode.
   POINT FOR THE COORDINATOR: the original saves every mode, so the screen's yolo switch (stored as
   `guarded`) would then come back at the next start in that project. Test: save plan, a new screen
   on the same scratch db and cwd starts in plan; with `--mode build` it starts in build.

### R21 (lane t3: chat_approval.rs, chat_session.rs) NOT TO BE MADE BEFORE THE USER DECIDES
Making "always allow in this project" permanent. Store side built and tested
(`project_settings_are_stored_as_the_original`): `store.allow_tool_in_project(&start_directory,
tool)` writes the original's row `{"version":1,"allow":[{"toolName":"<tool>"}]}` (scope project,
namespace permission, key ruleset; duplicates dropped); `store.project_rules(&cwd)` reads it (at
start, into the run's grant set); `store.remove_tool_from_project(&cwd, tool)` drops it (no
counterpart in the original's TUI). Today the grant lasts for the run by the user's order.

### R18b status: the ignored test exists
`chat_store::tests::rows_are_byte_equal_in_key_order` (`#[ignore]`), expected orders verified on the
original's rows with json_each: prompt `role,time,agent,modelSelection,contextSnapshot,semantics,
anchor,tools,model`; notice `role,time,agent,metadata,modelSelection,semantics,anchor,source,
synthetic,tools,visibility,model`; tool part `type,callID,declarationIndex,tool,metadata,state`.
Run today with `--include-ignored`: fails on the prompt (port: `...,modelSelection,tools,semantics,
anchor,model`). After the field order change in `UserMessageInfo` and `ToolPart`, remove the
`#[ignore]`.

## 2026-12-01 (seventh brief: the whole database, part 2 partly built; the calls are R20)

### R20 (lane t3: chat_agent.rs, chat.rs, chat_session.rs) usage, input history, delete
Everything named exists in `crate::chat_store` and is tested on scratch databases (chat_store tests
listed in lanes/t2/STATUS.md "Brief 7, part 2"). Nothing new is drawn on the screen.
1. Usage. After `begin_turn`: `recorder.set_tool_metadata(<every offered entry>.map(|e| &e.metadata))`.
   Where the stream's FinishStep is read (chat_agent.rs, `saver.finish = Some(..)`):
   `recorder.model_request_ended(Some(&reason), Some(&usage), &UsageEnd::Completed)` (without it
   `step_finished` writes the row later and its duration includes the step's tools). A model call
   that fails: `UsageEnd::Failed { error_type: "Error", code: None, message, retryable: None }`
   (Escape needs nothing: `turn_ended(Interrupted)` cancels the open request). The approval
   prompter: `recorder.tool_permission(id, ToolPermissionStep::Requested)` when it asks,
   `Resolved { allowed }` with the answer, `Denied` for a denial. Test (agent_loop.rs, scratch
   store): after a turn with a TodoWrite call, `model_usage` has one row per step (query_source
   main_turn), `tool_usage` one row (status completed, approval none), `turn_usage` one row.
2. Input history. A prompt that starts a turn: `store.record_input_history(&cwd, &session_id,
   &text, InputHistoryKind::Prompt)`; a prompt queued behind a running turn: `SteeredInput`; a typed
   slash command: `SlashCommand` (all but `/login` with an API key). Up/Down beyond the run's own
   list: `store.recall_previous_input_history(&cwd, skip)` (skip 0 = newest). Test: two prompts,
   a new ScreenStore on the same file recalls them newest first.
3. Delete (no command in the original's TUI; its protocol server's deleteSession): only if the
   coordinator wants a `/delete <id>`: `store.delete_session(id)`.

### R18b (owner of zc-contracts interfaces/session_store_port.rs) field order for byte-equal rows
Measured on the inventory probe's real rows (json_each order) against chat_store's scratch rows:
- user prompt message `data`: original `role, time, agent, modelSelection, contextSnapshot,
  semantics, anchor, tools, model`; port `role, time, agent, modelSelection, tools, semantics,
  anchor, model` -> in `UserMessageInfo` move `context_snapshot` after `model_selection` and
  `tools` after `anchor`.
- synthetic user message (notices, reminders): original `role, time, agent, metadata,
  modelSelection, semantics, anchor, source, synthetic, tools, visibility, model` (R18 lists the
  port's order) -> `metadata` first, then model selection, semantics, anchor, source, synthetic,
  tools, visibility.
- tool part `data`: original `type, callID, declarationIndex, tool, metadata, state`; port `..., tool,
  state, metadata` -> in `ToolPart` put `metadata` before `state`. The tool state's own order
  (`status, input, output, title, metadata, time`) already matches.
The ignored byte-order test asked by the brief is NOT written yet (lane t2 stopped on context).

### R17b (owner of zc-core tool/types.rs, lane t3's handlers) what ToolExecutionResult must carry
- `serialization: Option<Value>` (`{ returnedBytes, originalBytes, truncated, ... }`, set by the
  result-persistence formatter): usage `output_bytes`/`truncated` and the completed part's
  `metadata.serialization`.
- `display: Option<Value>` (file diffs of Write/Edit, Bash's display): the completed part's
  `metadata.display`, the reopened diff box.
- `read_file_state: Option<Value>` (Read, Write, Edit: path, mtime, range): the completed part's
  `metadata.readFileState`, restored on resume (the original restored 2 in the inventory run).
- `perf: Option<Value>` (`detail.command.exitCode` for Bash): usage `exit_code`.
Lane t2's store side for these (save + restore) is NOT built yet; today the usage row takes the
UTF-8 length of the model text and `output.exitCode`.

## 2026-12-01 (R-AGENT-2 in the store BUILT, the calls are R15b)

### R15b (lane t3, addition to R15: chat_agent.rs, chat.rs) the agent listing and two tool states
Self-contained; everything named exists in `crate::chat_store` and is tested on scratch databases
(chat_store tests `the_agent_listing_is_written_and_reopened_as_the_original` and
`a_validation_failure_and_a_call_cancelled_before_it_started_are_written_as_the_original`; rows
from lanes/t2/agent_listing_probe.ts, facts in lanes/t2/STATUS.md "R-AGENT-2").
1. WRITE. Where `chat_agent` attaches the listing (`collect_runtime_agent_listing(..)` gives
   `listing`, then `session.record_agent_listing(listing.delta)` and `attach(AGENT_LISTING_DELTA_SOURCE,
   ..)`), also call `recorder.agent_listing(&facts, &listing.delta, &listing.content)` (the body
   without the `<system-reminder>` tags; clone the delta before `record_agent_listing` takes it).
   Place: after the turn's `user_prompt` (or `task_notice`) row and before its first
   `step_started`. The row: a synthetic user message, semantics kind `system_reminder`, source
   `agent_listing_delta`, model-only, anchor `{turnId, origin: synthetic}`; its text part carries
   `metadata.runtimeMessage.agentListingDelta` (the structured delta). The step's parent stays the
   prompt; the round's ordered ids are prompt, listing, step. Do not route it through
   `recorder.reminder` (that call writes nothing for this source).
2. RESTORE. After `store.load(id)` on `/resume`, `--resume`, `--continue` (after the session's
   listing state is reset): `for delta in loaded.agent_listing.clone() {
   session.record_agent_listing(delta) }`, before the reopened session's first turn. Effect (probe
   B, C, D): no listing is sent again when the agent types did not change; when they changed only
   the delta is sent (`New agent types are now available for the Agent tool:` / `The following agent
   types are no longer available:` + the ambient note). A malformed saved delta counts as none.
3. HISTORY ORDER. A reopened reply's `RestoredPart::Reminder { source: "agent_listing_delta", .. }`
   goes into the request IN FRONT OF its round's user prompt (probe requests after resume: req0
   the listing, req1 `A prompt`; req5 the reviewer delta, req6 `C prompt`), as the live first
   request has it (A.req0, A.req1), although the rows store the prompt first.
4. TOOL STATES. A call that never started because the turn was cancelled (the
   `failed("Tool execution cancelled")` branch of chat_agent, which today leaves the row pending):
   `recorder.tool_settled(&call.id, &chat_tools::failed_execution(&call,
   CoreErrorType::ToolCancelled, "Tool execution cancelled".to_string(), None))`; the row is error
   `Tool execution cancelled`, state metadata `{}` (probe X), and a reopened session no longer
   counts it as interrupted. A `validate_input` failure needs nothing new:
   `recorder.tool_settled(id, &outcome.execution)` with the screen's own result writes the probe's
   row (V: error `Task ID is required`, metadata `{"modelContent":"<tool_use_error>Task ID is
   required</tool_use_error>"}`).
Expected tests (lane t3, agent_loop.rs with a scratch store): a first turn saves the listing row
after the prompt; the session reopened and a new prompt sent: the request carries no listing; an
Escape during the first of two calls: the second call's row is error `Tool execution cancelled`.

## 2026-12-01 (fifth brief: hooks for background subagents BUILT, the calls are R19)

### R19 (lane t3: chat_subagent.rs, chat_session.rs) Agent stage 2 with calls only
Everything named exists in `polybius::chat_tools_exec` and is tested at the port with a stand-in
subagent port (crates/polybius/tests/bash_tool.rs
`background_agents_notify_and_answer_task_output_and_task_stop_as_the_original` and
`a_sealed_child_queues_no_notice_for_its_background_commands`; texts from
lanes/t2/agent_task_probe.ts, facts in lanes/t2/STATUS.md "Brief 5, part 1"). All calls go to the
PARENT session's ports (`host.session.exec`) unless a child's ports are named.
1. The stop, once per session (before the first background launch): implement
   `SubagentTaskStop::stop_task(&self, task_id) -> Result<Option<RuntimeTaskSnapshot>, PortError>`
   as `Ok(parent_exec.stop_background_agent(task_id, &|| token.cancel(background_agent_stopped_reason(task_id))))`
   where `token` is that background child's own `CancelToken` (keep a map agent id -> token; it
   must NOT be the turn's token: in ZCodium a background agent is detached from the turn,
   `taskAbort.detachParent`), and register it with `exec.set_subagent_task_stop(Arc::new(..))`.
   From then on TaskStop on a `local_agent` id calls it (answer `{"message":"Successfully stopped
   task: <id> (<description>)","task_id":"<id>","task_type":"local_agent","command":"<description>"}`,
   the stopped notice follows mid-turn), and Escape/exit stop the running background agents
   through it with no notice (the coordinator's D3; `ChatSession::stop_background_tasks` and
   `shut_down` already call `exec.cancel_background_tasks()`, nothing new to call there).
2. The background launch: register the entry as the probe printed it (`running_task` with
   `is_backgrounded: Some(true)` and `output_file: Some(<root>/<parent session id>/<agent
   id>/output.txt)`; the runner's `createSubagentLifecycle`, the CLI's root is
   `<storage>/cli/agents`, the same storage as `chat_tools_exec::screen_adapter_options`'s
   `<storage>/cli/exec`; tests: a scratch root), answer `AgentOutput::AsyncLaunched` (zc-core's
   `formatAgentOutputForModel` gives the launch text of probe C) and run the child on its own
   thread under its own token.
3. The child's end, on the parent's ports: answered ->
   `exec.complete_background_agent(&agent_id, &AgentOutput::Completed { .. })`; failed ->
   `exec.fail_background_agent(&agent_id, &error_text)`. Both write the output files, end the
   registry entry, queue the notice once and wake the screen through the R14 path (idle notice
   turn, or the next mid-turn reminder); `false` means the task had already ended (it was
   stopped): do nothing more. A stopped child's run ends with its token cancelled: call nothing
   on the parent for it (the stop already ended the task; a `fail_background_agent` call is a
   harmless `false`).
4. Every child (foreground and background), when its run ends: on the CHILD's ports
   `child.exec.seal_background_task_notifications(NoticeSealReason::SubagentCancelled)` when its
   token was cancelled, else `NoticeSealReason::SubagentTerminal`; a cancelled child also stops
   its own background commands (`child.shut_down()`, as now). The seal is what keeps an ended
   child's background Bash from queueing notices nobody reads (probe S1/S1x).
5. Drop `BACKGROUND_NOT_BUILT` for the launch.
What the screen shows: the Agent row with the launch text; when the child ends, the idle notice
turn (or a mid-turn reminder) whose `<task-notification>` is the probe's; TaskOutput rows
(`not_ready` / `timeout` while it runs, `success` with `<output>` after); TaskStop row; after
Escape no notice turn. Expected tests (lane t3, agent_loop.rs on the scripted provider): a
background agent launched -> the parent's turn ends with the launch text in the Agent row -> the
child answers -> the next request (idle notice turn) carries the completed notice; TaskOutput on
the running agent -> the not_ready text; TaskStop -> the text above and the stopped notice in the
next request; Escape during a running background agent -> registry killed, its request aborted,
no notice turn.

### Answer to lanes/t3/REQUESTS.md R-AGENT-2 (saved agent listing deltas): DONE in the store
(coordinator's task of 05:30); the calls are R15b above.

## 2026-12-01 (fourth brief: saved sessions; stage 1 of lane t2 BUILT, the calls are R15)

### R15 (lane t3) the calls into chat_store.rs (everything named exists and is tested)
Everything lives in `crate::chat_store` (crates/polybius/src/chat_store.rs; its module text
lists the deviations; the probes: lanes/t2/session_rows_probe.ts, session_cases_probe.ts).
Every write call returns `Result<(), String>`: `Err(text)` comes ONCE, on the write that failed
(saving then stops for the run, later calls return `Ok` and write nothing): post `text` as one
error notice (`Conversation::notice(text, true)` or `NetEvent::Notice`) and go on.

A. Options (chat.rs `parse_args`, `ChatOptions`, `USAGE`). Add `--resume ID` (a value) and
   `--continue` / `-c` (a flag): `ChatOptions { resume: Option<String>, continue_session: bool }`.
   Both given: `Err(chat_store::RESUME_CONTINUE_CONFLICT.to_string())` (the original writes it to
   stderr and exits 1). USAGE gains `[--resume ID] [--continue|-c]`. Tests: `["--resume", "x",
   "-c"]` -> that error; `["-c"]` -> continue_session; `["--resume", "x"]` -> Some("x").

B. Start (chat.rs, where the session is made, before the first draw; NEVER in a test):
   ```rust
   let vars: Vec<(String, String)> = std::env::vars().collect();
   let home = zc_libs::fsx::home_dir().map(|p| p.to_string_lossy().into_owned());
   let opened = chat_store::session_db_path(&vars, home.as_deref(), &cwd)
       .and_then(|path| chat_store::ScreenStore::open(&path));
   ```
   `Ok(store)` -> `session = session.with_store(store)`; `Err(reason)` -> one error notice
   `chat_store::open_failed_notice(&reason)` ("Sessions are not saved: <reason>"), run unsaved.
   `--continue`: `store.latest_session(&cwd)`; `Ok(None)` -> print
   `chat_store::no_resumable_session(&cwd)` to stderr and exit 1 (cli/src/resume.ts throws at
   start). `--resume ID` or the found session: do E2 before the first draw; a load error: print
   it to stderr ("Session not found: <id>") and exit 1.

C. ChatSession (chat_session.rs): `todos: Arc<dyn ToolSessionStore>` (was
   `Arc<ScreenTodoStore>`; chat_tools.rs `context.session_store = Some(self.session.todos
   .clone())` stays); new field `store: Option<chat_store::ScreenStore>`; `ChatSession::new`
   keeps the in-memory ScreenTodoStore and `store: None` (every test); `with_store(store)` sets
   `todos = store.session_port()` and `store = Some(store)`. Add
   `fn facts(&self, model_id: &str, tool_names: Vec<String>) -> chat_store::SessionFacts`:
   `session_id`, `start_directory` = the start working directory, `cwd` =
   `current_directory()`, `model_id`, `mode` = `mode().mode`, `plan_enabled` = `mode().plan_on()`,
   `env_info: Some(env_info.clone())`, `tool_names` = `ChatTools::names()` (request order).
   Build the facts fresh at every call below (cwd and mode move during a turn).

D. The turn (chat_agent.rs). `TurnSpec` gains `recorder: Option<chat_store::TurnRecorder>`
   (chat.rs: `session.store.as_ref().map(|s| s.begin_turn(&session.session_id))`, one per
   turn). In `turn_loop`, in this order (the original's write order):
   1. prompt turn: `recorder.user_prompt(&facts, text)` before the first request (text = what
      the screen sends as the user message); notice turn (`run_notice_turn`):
      `recorder.task_notice(&facts, body)` instead.
   2. every `PartChange::Reminder(part)` when it is applied: `recorder.reminder(&facts,
      &part.source, &part.body)` (writes `todo_reminder` and `task_notification`; `runtime_mode`
      and `plan_mode_exit` are not saved by the original and the call does nothing).
   3. `PartChange::StepStarted`: `recorder.step_started(&facts)`.
   4. a reasoning part ends (the step's text or tool calls begin, or the step ends):
      `recorder.reasoning(&text, start_ms, end_ms)`; an answer text part ends:
      `recorder.text(&text, start_ms, end_ms)` (wall ms of the first and last delta).
   5. each parsed tool call, in the model's order, before any permission check:
      `recorder.tool_pending(&call.id, &call.name, &call.input)`.
   6. just before `ChatTools::execute` for that call (also for calls that will be denied):
      `recorder.tool_running(&call.id)`; after it: `recorder.tool_settled(&call.id,
      &outcome.execution)` (see E).
   7. `TextStreamPart::FinishStep`: after the step's tool results,
      `recorder.step_finished(finish_reason.as_str(), &StepUsage { input, output, total,
      reasoning, cache_read, cache_write })` from `usage` (absent numbers 0, total None).
   8. `PartChange::FollowUp(text)`: `recorder.follow_up(&facts, &text)` (after step_finished,
      before the next step). `PartChange::Continuation`: NO call (the original saves none).
   9. end: normal -> `recorder.turn_ended(TurnOutcome::Completed)`. Escape: first
      `reasoning`/`text` for the open parts with what streamed, `tool_settled` for each call
      that ran (its cancellation outcome) and `step_finished` if the step's batch ended, then
      `turn_ended(TurnOutcome::Interrupted)`. Endpoint or loop failure: no part calls for the
      open parts (the original saves none), `turn_ended(TurnOutcome::Failed(message))`.
   10. after every turn: `if let Some(text) = store.take_notice()` -> one error notice (a stop
      inside TodoWrite's session port).
   Screen: nothing new is drawn. Test (agent_loop.rs, scripted provider, store at
   `ScreenStore::open(<beside the test exe>)`, NEVER the real root): after a turn with
   reasoning, text, a TodoWrite and a Read call, `store.load(id)` gives 3 messages, the
   RestoredParts [StepStarted, Reasoning, Text, Tool, Tool, StepFinished, StepStarted, Text,
   StepFinished] and the todo; chat_store's own tests pin each row against the original.

E. `ToolOutcome` (chat_tools.rs) gains `execution: ToolExecutionResult` on every path: the
   handler's result as returned (before formatting); a denial: the result `denied_outcome`
   builds (error.message = the denial text); runtime-schema failure: `success: false`,
   `error.message: "Tool input failed inputSchema validation"`, `model_content:
   Some(Text(<the <tool_use_error>InputValidationError ... text>))` (pinned); registry miss:
   `error.message: "Tool not found: <name>"`, no model content (pinned); Escape during a
   handler: error.message = the entry's `cancellation.user_visible_message` (Bash: "Bash was
   cancelled and the child process was asked to stop", pinned); `validate_input` failure and
   cancel-before-start: error.message = the message, model content = the `<tool_use_error>` text
   (NOT pinned yet). `started_at`/`completed_at`: wall ms around the handler (0: the recorder
   uses its own times).

F. Mode and model. `ChatSession::set_mode` / `set_yolo` / the plan flag: before changing the
   mode, `store.set_execution_state(&session_id, mode, plan_enabled)`; an `Err` is one notice
   and the change still happens (D3). `/model ID`: `store.set_model(&session_id, ID)`.
   Both write only once the session's row exists. Test: after `/mode plan` on a saved session,
   `store.load(id).mode == Some((Plan, true))`.

G. Commands (chat.rs `command`, COMMANDS list for /help):
   1. `/resume` with no argument: `store.list_sessions(&cwd, 50)` ->
      `chat_store::session_list_text(&list)` as a notice (title, prompt, per session the
      title, `<short id> | <dir> | <YYYY-MM-DD HH:MM> | root` and `/resume <id>`; none: "No
      saved sessions found for this directory.").
   2. `/resume ID` (and `/continue` with no argument = `store.latest_session(&cwd)`, none ->
      error notice `no_resumable_session(&cwd)`): `store.load(ID)`; `Err(text)` -> error notice
      ("Session not found: <id>"); `Ok(loaded)` -> interrupt a running turn, clear the
      transcript, `session.session_id = loaded.info.id`, `Conversation::restore(&loaded.items)`
      (new in chat_state.rs: User -> Item::User, TaskNotice -> Item::TaskNotice, Reply -> a
      finished Reply whose PartList gets, per RestoredPart, Reminder -> PartChange::Reminder,
      FollowUp -> PartChange::FollowUp, StepStarted/StepFinished -> the same, Reasoning/Text ->
      the same, Tool -> PartChange::ToolCall (the screen's row from tool + input) then its
      result `ModelToolResult { content: state.model_text(), is_error: !Completed }`), sidebar
      todos = `loaded.todos`, mode + plan = `loaded.mode` (no store write), the memory's session
      id follows; notice `format_resume_result(&id, &loaded.info.directory, &loaded.counts)`.
      `loaded.model` differing from the endpoint's model: keep the endpoint's (one model).
   3. `/new` and `/clear`: an argument -> notice "Usage: /new"; else interrupt, clear the
      transcript, `session.reset()` (new `sess_` id), notice
      `chat_store::format_new_session_result(&id)` ("Started new session <id>."). The row comes
      with the first prompt.
   Tests: `/new x` -> "Usage: /new"; `/new` -> "Started new session sess_..."; with a scratch
   store holding one written session: `/resume` lists it, `/resume <id>` restores it and the
   next request's history equals the live one's (`Conversation::history_messages`), the
   sidebar shows its todo; `/resume sess_none` -> "Session not found: sess_none".

### R16 (coordinator) files for the session helpers, or leave them inside chat_store.rs
The first stage needs: titleFromInput, slugify, projectIdFromDirectory
(zc-core runtime/helpers/project.rs, skeleton), buildExecutionStateEntry
(zc-core runtime/execution_state.rs, skeleton), formatResumeResult/formatNewSessionResult,
buildSessionSelection, shortId/formatTime (zc-cli command_center/formatters.rs, selections.rs,
utils.rs, skeletons). Either grant lane t2 these files (one TS file = one Rust file) or accept
copies inside chat_store.rs with the TS names in their doc text.

### R18 (owner of zc-contracts interfaces/session_store_port.rs, low) key order of two rows
The store writes `data` by serializing the contract structs, so keys come in struct-field
order; the original writes object-literal order. Same content, different bytes, in two
places (found by chat_store's tests): `UserMessageInfo` (port: agent, modelSelection, tools,
synthetic, source, visibility, semantics, anchor, metadata; original: agent, metadata,
modelSelection, contextSnapshot, semantics, anchor, source, synthetic, tools, visibility) and
`ToolPart` (port: tool, state, metadata; original: tool, metadata, state). Assistant messages,
text/reasoning/step parts and the tool states already match. Readers parse JSON, so nothing
breaks; byte equality with ZCodium's rows needs the field order changed.

### R17 (owner of zc-core tool/types.rs, later) result fields the saved rows need
`ToolExecutionResult` has no `display`, `serialization`, `readFileStateMetadata`. The
original saves them in a completed tool part's metadata; resume restores the read-file state
from `readFileState` (11 restored in the probe) and the TUI redraws diffs from `display`.
Without them a reopened session needs a fresh Read before Edit, and Write/Edit rows reopen
without their diff. Not needed for the first stage.

## 2026-12-01 (third brief)

### R14 (lane t3, chat_agent.rs + chat.rs) deliver background completion notices
Lane t2's side is done and tested at the port (crates/polybius/tests/bash_tool.rs
`completion_notices_are_handed_out_once_in_the_original_form`). When a background command ends,
its `<task-notification>` is queued on the session's port (claimed once in the registry: it is
handed out once, and not at all after a TaskOutput read of the same end, nor for tasks that
Escape or exit stopped). Pinned on the original by `lanes/t2/notice_probe.ts` (ZCodium's
`drainPendingRuntimeCommandsForActiveLoop`, `drainRuntimeCommandQueue`,
`persistBackgroundTaskNotificationBatch`, `buildProviderRequestMessages` with mid-conversation
system messages off, which is the case unless the model has `supportsMidConversationSystem`):
the model reads each notice as a USER message
`<system-reminder>\n[SYSTEM NOTIFICATION - NOT USER INPUT]\n...\n\n<task-notification>...</task-notification>\n</system-reminder>`.
The functions return the body (everything between the tags), already formatted:

1. Mid-turn, in `chat_agent::turn_loop`, at the top of the loop, before `step_reminders` is
   computed, only when at least one request of this turn has been sent (`record.step >= 1`,
   ZCodium: `modelStepCount > 0`) and `continuations == 0` (not while a cut answer continues):
   ```rust
   for body in spec.tools.session().exec.take_background_task_notices() {
       record.apply(
           PartChange::Reminder(ReminderPart { source: "task_notification".to_string(), body }),
           &mut ids,
       );
   }
   ```
   and post each as `NetEvent::Part` like the reminders. Each body is ONE user message
   (`ReminderPart::message()` adds the tags), placed after the step's tool results and before
   the step's other reminders (ZCodium drains notices before it adds reminders; a notice never
   lands between two results of one tool batch). Check: ZCodium's reminder rules see a notice
   as a synthetic, not a real, user message; `record.reminder_entries()` files the part as an
   attachment of source `task_notification`.
2. Idle, in chat.rs: when the session starts, `session.exec.set_background_task_notice_wake(
   Arc::new(move || { let _ = tx.send(NetEvent::<a new wake event>); }))`. On that event, and
   after every turn ends, when no turn runs:
   `if let Some(body) = session.exec.take_background_task_notice_batch()` start a turn whose last
   message is `ReminderPart { source: "task_notification".into(), body }.message()` (all pending
   notices in one message, joined by a blank line; ZCodium starts the turn at once and merges
   what is pending into it). That turn is not a user prompt: no user row, no memory recall of
   the prompt, and reminder history without a real user entry for it.
3. Painted rows (ZCodium's terminal screen): no row for the notice itself (it is model-only;
   reminder parts are not drawn). An idle notice turn shows what any turn shows: the status
   goes to thinking, then the step's thinking row and the model's answer rows.
4. Nothing to do for Escape and exit beyond R10: `cancel_background_tasks()` claims the
   notices of the tasks it stops, so no notice and no wake follows a user's stop. A task the
   model stops with TaskStop does send its notice ("Background command \"...\" was stopped"),
   as in ZCodium.
Then the Bash answer's "You will be notified when it completes" is true.

### R13 (coordinator; zc-contracts tools/task_output.rs, owner lanes s02/q1/q3) absent `block`
`task_output_input_schema().parse(&json!({"task_id": "a"}))` fails with "Invalid input: expected
boolean, received null" at `block`; the original parses it to `{"task_id":"a","block":true,
"timeout":30000}` (lanes/t2/task_tools_probe.ts line `parse.defaults`). Cause: the file's
private `semantic_boolean` wraps `boolean().default_(true)` in `preprocess`, and the preprocess
hands the absent value on as `null`, so the default never applies. Effect on the screen: a
TaskOutput call that leaves `block` out is refused with an InputValidationError (the provider
schema marks `block` required, so a model rarely does). Fix in that file (or in zc_schema's
`preprocess`, if an absent value should stay absent there): leave an absent value absent.

### R12 (lane t3 or coordinator, later) context fields for the runtime task services
ZCodium passes `runtimeTaskRegistry` and `backgroundTaskControlPort` on `ToolExecutionContext`
(tool/types.rs, lane t3) and the registry on `ToolInputValidationContext`. Lane t2 bridged it
without touching those files: `zc_core::tool::handlers::bash_background_lifecycle::
runtime_task_ports(context)` reads `RuntimeTaskPorts { registry, background_task_control,
tracker }` from `context.bash_background_lifecycle` (the screen's LazyExecutionAdapter supplies
them). Nothing is needed now. If the fields are ever added, lane t2 switches `runtime_task_ports`
to read them (one function) and TaskOutput's `validateInput` then checks unknown ids before the
permission step, as the original does.

### R11 (lane t3 or coordinator, low priority) workflow-notification-copy.ts
`crates/zc-core/src/runtime_task/workflow_notification_copy.rs` (lane t3's list, a skeleton)
holds `formatWorkflowProviderStopError`, which `runtime_task::notification` calls for a workflow
run stopped by a provider (`failure.providerStop`), plus three functions notification.ts
re-exports. Until it is ported, lane t2's notification writes the plain `<error>` line for such a
run. When it exists, lane t2 adds the call (one branch) and the re-exports. No workflow runs on
the chat screen, so nothing visible waits on this.

## 2026-12-01 (Block B)

### R10 (lane t3, chat.rs / chat_session.rs) Escape and exit stop the background tasks
The coordinator's order: Escape and the screen's exit kill every background process group the
screen started. Lane t2's API: `session.exec.cancel_background_tasks() -> Vec<String>`
(`polybius::chat_tools_exec::ExecPorts`; stops every running background task: SIGTERM to its
process group and descendants, SIGKILL 1.5 s later; returns the task ids). Needed calls:
1. On Escape (where the turn's cancel token is cancelled): also call
   `session.exec.cancel_background_tasks()`. A turn's cancel token alone does not reach tasks
   that are already in the background (the original detaches them from the turn on purpose).
2. On the screen's exit: `session.exec.cancel_background_tasks()`, then
   `session.exec.execution.as_ref().map(|port| port.close())` (close also stops and joins
   everything that still runs). Proof on lane t2's side: crates/polybius/tests/bash_tool.rs
   `background_commands_run_on_and_the_stop_of_the_screen_kills_their_process_groups` (pids from
   /proc, every member of both process groups gone within 4 s).
Nothing else changes for t3: `chat_tools.rs` already hands `exec.bash_background` to the Bash
context, which is now set (`chat_tools_exec::ports()`).

## 2026-11-30 (Block B)

### R9 (coordinator) the runtime task registry files for Block B
TaskOutput (task-output.ts) and the background tracking (background-tasks.ts,
background-task-registry.ts) read and write `RuntimeTaskRegistry`
(`core/src/runtime-task/registry.ts`, 314 lines) and format completions with
`formatTaskNotification` (`core/src/runtime-task/notification.ts`, 417 lines, plus
notification-policy.ts, 18 lines). Their Rust files are one-line skeletons owned by lanes t1/t3:
`crates/zc-core/src/runtime_task/registry.rs`, `notification.rs`, `notification_policy.rs`.
Request: move these three to guard-manifest/lanes/t2.files (lane t2 ports them whole), or tell
me who ports them and when. No `tool/types.rs` change is needed: TaskOutput/TaskStop entries
are built with the registry captured in their handlers (a documented seam), as Bash already
gets its lifecycle port from `ExecPorts`.

## 2026-11-30 (second brief, Block A)

### R5b (for lane t3, chat_tools.rs) nothing to change in code; doc text is stale
`chat_tools::bash_runtime_capability` already passes mode, working directory and workspace
root. `resolve_bash_permission_capability` now also answers in every mode with the read-only
capability (`read_only: Some(true)`, `needs_approval: Some(false)`, `destructive: Some(false)`,
risk low, scope none) for a read-only line; the permission service then allows it in build mode
(`mode.build.readOnly`). Proven on the screen side in crates/polybius/tests/bash_tool.rs
(`read_only_commands_run_without_the_panel_and_the_rest_asks`). Only the doc comments of
`SessionGate` ("Not ported yet (lane t2): read-only Bash commands ...") and of
`bash_runtime_capability` are out of date. `safety.bash.unread-command` now means: the shell
parser rejects the line (parse error, or the parser stopped early) and it holds a dangerous word.

### R8 (for lane t3, optional) the Bash rule policy
`zc_core::tool::handlers::bash_command_permission_policy::resolve_bash_permission_rule_policy(
&call.input, Some(&context)) -> Option<BashPermissionRulePolicy>` implements
`ToolPermissionRulePolicy`; `PermissionService::check_permission`'s `rule_policy` parameter
takes it (`Some(&policy)`). The screen passes `None` today, so saved rules apply to Bash as
whole-tool rules only, which matches the user's tool-wide "always allow" decision; hook it up
only if prefix rules (`npm run build:*`) should ever be offered or honoured.

### R6 (coordinator) crates/zc-libs/src/bash/mod.rs module text
It says "NOT YET PORTED: every module below is empty." Proposed text: "`zc_libs::bash`: a
parser for Bash command lines, a port of the `unbash` npm package (4.0.1) that the command
analysis of ZCodium calls (printer.js not ported: unused)."

### R7 (coordinator) the command registry data (1.9 MB) as a file beside its module
Create `crates/zc-core/src/tool/handlers/generated/bash_command_registry.json` from line 9 of
`Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/handlers/generated/bash-command-registry.ts`
(the object literal after `= ` up to the final `;`; it is valid JSON), and add the path to
guard-manifest/lanes/t2.files. Then lane t2 replaces `BASH_COMMAND_REGISTRY_JSON = "{}"` with
`include_str!("bash_command_registry.json")` (the parser for its shape is written and tested)
and pins the registry rows of the rule policy and of tool_perf's command category against the
original. Until then: no stable prefix for executables outside the policy's own overrides, and
tool_perf names every executable "other". The screen does not use either today.

## R5 (for lane t3, chat_tools.rs gate) guarded mode: the Bash call to make
For a call of the tool named `Bash`, before the permission service decides, compute the runtime
capability with

```rust
use zc_core::tool::handlers::bash::resolve_bash_permission_capability;
use zc_core::tool::types::ToolRuntimePermissionCapabilityContext;

let runtime = resolve_bash_permission_capability(
    &call.input,
    Some(&ToolRuntimePermissionCapabilityContext {
        mode: Some(session_mode),                  // CollaborationMode::Guarded in guarded mode
        bash_shell_selection: None,                // the screen has no selection yet: POSIX is assumed
        runtime_scope: None,
        working_directory: Some(current_directory),
        workspace_root: Some(workspace_root),
    }),
);
let capability = resolve_runtime_permission_capability(entry, runtime.as_ref());
```

and hand `capability` to the permission service (`zc_core::permission::service`), whose guarded
branch already turns `user_approval_rule: Some(rule)` into the single-use question
("Dangerous command requires your approval for this execution", approval mode `user-once`).

What it returns:
- `Some(ToolRuntimePermissionCapability { user_approval_rule: Some("safety.bash.<rule>"), .. })`
  for a dangerous command in guarded mode: `remove-critical-path` (rm of a tree, of several
  targets or of a glob), `git-reset-hard`, `git-clean-force`, `git-push-force`,
  `git-discard-tree`, `git-stash-clear`, `git-worktree-force-remove`, `find-delete`,
  `system-storage` (dd, mount with arguments, umount, mkfs), `rsync-delete`; also behind
  `sudo`, `env`, `time`.
- `Some(... user_approval_rule: Some("safety.bash.unread-command") ..)` (interim, not a rule of
  the original) in guarded mode for a command this port cannot read yet (anything beyond one
  command of plain words) whose text could hold a dangerous command (after quote and backslash
  removal a word `rm`, `find`, `dd`, `mount`, `umount`, `mkfs`, `mkfs.<type>`, `rsync`,
  `robocopy`, or `git` with `reset|clean|push|checkout|restore|stash|worktree`). Example:
  `rm -rf "build"`, `cd x && rm -rf y`. Treat it exactly like the other rules (single-use ask).
- `None` for everything else: any mode other than guarded; a harmless command; an unreadable
  command without such a word (`ls | wc -l`, `cat "a b"`); a legacy shell selection. The
  original's own rule for a command its matcher cannot read is `None` too (guarded then runs it
  without a question, `mode.yolo`); the interim rule above only exists because this port reads
  fewer commands than the original until the full parser lands.
- (Superseded 2026-11-30 by R5b: read-only commands are answered now, and the interim rule
  applies only to lines the full parser rejects.)

The faithful matcher itself, if the gate wants the range for a highlight:
`zc_core::tool::handlers::guarded::command::match_dangerous_command(command, dialect) ->
DangerousCommandResult::{Matched { rule_id, start, end }, NotMatched, Unsupported}` (start/end
are UTF-16 offsets in the command).

## R1 (with lane t3) chat_tools.rs `execute`: Escape during a handler
Unchanged, see the stage 1 report: an `Ok` after `cancel.is_cancelled()` should become the entry's
`cancellation.user_visible_message`, as ZCodium's `executeWithTimeout` does.

## R2 (with lane t3) chat_tools.rs `is_error_output`: the Bash branch
Unchanged: `if tool == "Bash" && output.interrupted is bool` then
`is_bash_output_provider_error(output) || interrupted`
(`zc_core::tool::handlers::bash_model_content::is_bash_output_provider_error`).

## R4 (coordinator decision taken) background lifecycle bridge
Bridge in crates/polybius/src/chat_tools_exec.rs (mine), stage 2.
