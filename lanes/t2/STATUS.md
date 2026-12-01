# Lane t2 status -- 2026-12-01 (fifth brief: hooks for background subagents)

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
