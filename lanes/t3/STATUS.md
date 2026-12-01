# Lane t3 status

## BRIEF-2 Block B, first part (2026-11-30, in progress; WebFetch and ReadSessionContext)

Coordinator's two settles from Block A, done:
- Todos stay in memory for the screen's run (`ChatSession::todos`, `ScreenTodoStore`). The
  original saves them through `SessionStorePort.updateTodos` of its SQLite session store:
  adapters/src/storage/session-store/repositories/todos.ts (`readTodos` / `updateTodos`, the
  session's `todos` table), ported as zc-adapters storage/session_store/repositories/todos.rs
  (lane a1).
- The question panel never cuts an option: help row first, then the question's extra wrapped
  rows (deviation from the original's plain bottom cut); test
  `chat_approval::tests::a_question_with_four_options_shows_every_option` (two question lengths,
  widths 56 and 30).

WebFetch, done and tested (probe lanes/t3/webfetch_probe.ts; zc-core 9 webfetch tests, zc-adapters
4 http tests, polybius 2 screen tests + 1 decision test, golden definition test):
- zc-core tool/handlers/webfetch*.rs (all eleven files): URL rules (WHATWG `zc_net::url`), the
  literal egress guard (ipaddr.js 1.9.1 classes as the original resolves them), redirects (same
  host up to `www.`, ten at most), HTML to markdown with the original's expressions (`JsRegex`),
  node's status texts, the processing prompt, the 15-minute cache, the network status events.
  Not ported: `maybePersistRawContent` (no artifact store port in the context).
- tool/types.rs: context ports `http_client_port` (contracts' `HttpClientPort`) and `model`
  (`ToolModelPort`: max output tokens, generate_text).
- zc-adapters http/index.rs, response_body.rs, public_egress_policy.rs: the HTTP client port over
  `zc_net` (proxy policy of the settings and environment with the captured user proxy for web
  fetches, extra CA bundle, trace header, body limit, port error codes). Not ported:
  `createPublicEgressLookup` (zc_net has no lookup hook; the public egress check runs before the
  request only).
- polybius: `ChatSession::http_client` (the web fetch adapter with the process environment);
  `chat_agent::EndpointModel` (the turn's model, non-streamed, no tools, output limit
  `--max-tokens` or 4096) installed by `run_turn` through `ChatTools::set_model`; WebFetch
  registered after ExitPlanMode.
- Permission (pinned): build, edit and plan mode ask (`mode.build.sideEffect`) except the
  preapproved documentation hosts (`tool.webfetch.preapproved`); guarded (the yolo switch) and
  yolo run it without a question (`mode.yolo`). "Always allow in this project" grants every
  WebFetch call (the user's tool-wide rule; the original suggests the URL).

ReadSessionContext, done as far as the screen can reach it (probe
lanes/t3/read_session_context_probe.ts; zc-core tests in tool/handlers/read_session_context.rs,
session_context/{read_session_context,references,utils}.rs; polybius golden test and screen test):
- tool/registry.rs: only `tool_description_for_provider` (description plus `Usage:` list of the
  model instructions), used by `ChatTools::tool_set`; the definition equals the golden one.
- The session store port (`ToolSessionStore`) gained `get_session` and `messages`; the screen's
  store answers no session (nothing is saved), so every session, the current one included, is
  `Session <id> was not found.`; a store error gives the original's failed output; topic for
  another session is refused; `current` without topic is refused by the schema.
- Not ported (unreachable on the screen, named in the module texts): the cleaned transcript and
  the lite extraction (`buildSessionContextMaterial`, session-context/parts.ts,
  `activeSessionMessages` of the hydrator, agent/compact-session.ts, `extractWithLite`) and the
  topic strategy (session-context/topic-archive.ts, topic-resource.ts). A store that has the
  session gets the error `ReadSessionContext cannot read a saved session's messages in this port
  yet`.
- Offer order now: AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Glob, Grep, Read,
  TodoRead, TodoWrite, WebFetch, Write, ReadSessionContext (then the memory tools).

## BRIEF-2 Block A (2026-11-30, done and reported)

Final checks: `x mine` 0 diagnostics (whole build 0 errors), `x clippy-mine` 0 findings in
zc-core, zc-tui, polybius; tests: zc-tui 28/28, polybius 94/94, zc-core 124 passed and 2 failed,
both in lane t2's files (REQUESTS.md item 5). Probe: lanes/t3/block_a_probe.ts.

Done and tested:
- zc-core: tool/handlers/todo.rs, ask_user_question.rs, plan_mode.rs, plan_mode_prompts.rs;
  runtime/helpers/plan_file_continuity.rs (read-back entry not ported), runtime_reminders.rs
  (history read through `ReminderHistoryEntry`; synthetic metadata fn not ported);
  tool/executor/permission_input.rs (runtime schema stands in for the JSON Schema check),
  permission_response.rs (denial carried as CoreError); tool/types.rs: context ports
  `session_store` (`ToolSessionStore`: readTodos/updateTodos) and `session_mode_port`.
- zc-tui: app_question_state.rs, app_question_panel.rs (view struct), app_permission.rs
  (AskUserQuestion branch, zod 3 issue texts), app_approval.rs (`handle_approval_key` takes a
  `TuiKeyEvent`, routes questions), app_model.rs (`QuestionPromptState`, `question_state`),
  app_selection_keyboard.rs (only `TuiKeyEvent`, `clamp_index`, `printable_key`),
  app_sidebar.rs (only the todo section), app_sidebar_layout.rs (only the widths),
  app_events.rs (only the TodoWrite todo parsing), app_locale.rs (whole).
- polybius (done, tests pass): chat_tools.rs registers the five tools (EnterPlanMode with the
  screen's search switch), gives every call the todo store and the mode switch, runs a
  `Modify { input }` answer with that input, golden definition test, the five tools' decisions
  in six mode combinations; chat_approval.rs reads answers through
  `interpret_permission_response`, draws the question panel (fixed height 10), maps keys to
  `TuiKeyEvent` (`tui_key`); chat_session.rs: plan mode as a flag on top of the mode
  (`set_mode(Plan)` keeps the mode, `tui_mode()`), `mode_port()` (EnterPlanMode/ExitPlanMode),
  `plan_exit_reminder`, `ScreenTodoStore`, `reminder_history`, yolo remembers the whole mode;
  chat_agent.rs attaches the plan exit notice, the plan reminder, the TodoWrite reminder before
  each request (first step: in front of the prompt; later: after the tool results; none during
  output-token continuation); chat_parts.rs `PartKind::Reminder` (history, `lead_messages`,
  `reminder_entries`); chat_state.rs `todos` from TodoWrite results, lead reminders in the
  history; chat_view.rs sidebar todo section (`\u{25bc} Todos`, progress, six todos, `+N more`);
  chat.rs keys to the question panel, mode label and Shift+Tab from `tui_mode()`.
- Tests added in tests/approval.rs (scripted model, painted screen): question panel and answers,
  declined question, plan mode enter/remind/approve/exit with the plan file, ExitPlanMode outside
  plan mode, plan reminder before the prompt, TodoWrite to the sidebar.
- chat_tools `the_four_modes_decide_as_the_original`: `rm -fr ~` and `cd x && rm -rf y` now get
  the original's `safety.bash.remove-critical-path` (lane t2's parser reads them); expectations
  updated to the original's values.

Decisions and deviations (Block A):
- No mid-conversation system messages: reminders go as `<system-reminder>` user messages, placed
  as the original's projection places them with `useMidConversationSystem` false (probe
  `projection` lines). The screen's model has no `supportsMidConversationSystem` property.
- Plan reminder history lives in `ChatSession::reminder_history` (the runtime's entries); it is
  reset by `/clear`.
- The screen's mode label follows plan mode at once (every frame reads the session); the original
  TUI updates it with the turn's result.
- The question panel cuts content beyond its six text rows, as the original's fixed box (a
  question with four options loses the help row).
- `prepare_permission_input` checks with the runtime (zod) schema; the executor's JSON Schema
  validator and input normalization are not ported.
- `ToolSessionStore` is a two-method port in place of the whole `SessionStorePort`.
- Todos are kept per session id for the screen's run (ZCodium: session store on disk).

Not ported (Block A scope): broker.rs (`ManualPermissionBroker`, `DenyPermissionBroker`): the
screen answers through its own requester and prompter, nothing calls a broker; permission_flow.rs,
permission_request.rs, approval_gate.rs (the screen's gate and prompter do their part; hooks,
prepareApproval previews, the responder race are not on the screen);
runtime/session_mode_port.rs (needs the runtime; `chat_session::ScreenModePort` is its screen
counterpart); `readApprovedPlanFileReferenceEntry` (no reader of the plan file yet).

Stage reached before BRIEF-2: second block reported. Done since the first report: lane t2's R1 and R2,
repairs 4 to 6, the Bash long-command check, the four permission modes with the ported permission
core (most of stage 3), the user's tool-wide "Always allow in this project", the user's yolo
toggle, lane t2's R5 (the dangerous-command matcher), the memory call sites, lanes/t3/API.md.
Not started: the rest of stage 3 (broker, the executor's permission flow files), stage 4, stage 5.

## What the screen does now (additions to the first block)

- Permission modes (the original's four, `app-mode.ts`): Shift+Tab cycles plan, build, guarded,
  yolo; `/mode [plan|build|edit|guarded|yolo]` with the original's texts; `--mode` /
  `POLYBIUS_MODE` with the original CLI's error text; the mode list under `/mode` (the original's
  descriptions, the current one marked); the input box's title is the mode (as the original's
  input pane); a `mode` row in the sidebar. Decisions: the ported `PermissionService`
  (210 decisions over 21 capabilities and 10 mode combinations pinned against the original).
- THE USER'S YOLO TOGGLE: F5, `/yolo`, `/yolo on|off`, `--yolo`. On: the original's `guarded`
  mode (every tool call runs without the panel; a command lane t2's matcher flags asks once, with
  Allow once and Deny only); off: back to the mode before. Labels on the screen: guarded is shown
  as `yolo` (input box title `YOLO ON: dangerous commands still ask (f5 off)` in bold warning
  colour), the original's `yolo` (nothing asks) as `Unrestricted` (title `UNRESTRICTED: nothing
  asks` in bold error colour). Status row: `yolo ON: ...` / `yolo off: back to Build.`; Shift+Tab
  says `Mode switched to yolo.` / `Mode switched to Unrestricted.`; `/mode guarded|yolo` adds
  `On this screen: ...` to the original's text. Sidebar keys: `f5 yolo: ON|off`, `shift+tab
  permission mode`.
- THE USER'S "ALWAYS ALLOW IN THIS PROJECT": stores a rule for the whole tool (Bash: every later
  Bash call; Write: every Write; Edit: every Edit and Write, the original's Edit-covers-Write
  coupling). The panel says what it grants (`Always allow grants: every Bash command in this
  project (dangerous commands still ask)`). A command the matcher flags still asks under such a
  rule (single-use question). The rules hold until the screen exits (not persisted).
- Bash in the panel: the input row shows the whole command (the original cuts it at 120 cells but
  shows it whole in its scope row, which the tool-wide rule replaced).
- Dangerous commands: lane t2's `resolve_bash_permission_capability` (R5): `safety.bash.<rule>`
  for what the original's matcher flags, `safety.bash.unread-command` for a command lane t2 cannot
  read yet that holds a dangerous word (`rm -fr ~`, `cd x && rm -rf y`). Not yet: read-only Bash
  commands (`ls` asks in build mode; the original runs it) and the Bash rule policy (lane t2).
- Memory (coordinator's chat_memory): on at start unless `--no-memory` or `POLYBIUS_MEMORY=off`;
  recall before the first request (reminder message, one dim row `memory: N earlier turns
  recalled`), the prompt and the whole trace recorded; `/memory`, `/memory last`, sidebar row,
  flush at exit; the memory tools offered after the others. Tests use only scratch stores
  (`ChatSession::new` keeps the memory off).
- Repairs: Read on a directory equals the original (5 cases pinned); the home file is called
  "instructions" (sent as the user's default instructions) and `--system` "custom system prompt"
  in the usage text, `/system`, `--check`, the empty screen, the sidebar; the empty screen lists
  the offered tools; the environment block and the date are taken once per session (start
  directory, as ZCodium builds its context once), `/clear` takes them again.
- Lane t2's R1 (a result after Escape is the cancellation) and R2 (`is_error` for Bash) are in
  `chat_tools.rs` (15 rows pinned).

## Probes (`./x js <file>`)

approval_probe.ts, approval_long_command_probe.ts, bash_rules_probe.ts, file_tools_probe.ts,
mode_probe.ts, permission_probe.ts, permission_service_table.ts (generates the service's test
table), read_directory_probe.ts, tool_result_error_probe.ts, tool_transcript_probe.ts.

## Files

| file | state |
|---|---|
| zc-core permission/service.rs | done |
| zc-core permission/rule_matching.rs, plan_mode_policy.rs, workflow_draft_path.rs | done |
| zc-core permission/index.rs | done (re-exports the service; the broker is not ported) |
| zc-core permission/broker.rs | not ported: the screen answers with its own prompter |
| zc-core tool/webfetch_preapproved.rs | done |
| zc-core tool/executor/permission_capability.rs | done except the entry's resolver (the caller passes the runtime capability) |
| zc-core tool/executor/permission_rules.rs, permission_suggestions.rs | done |
| zc-core tool/executor/permission_flow.rs, permission_request.rs, permission_response.rs, approval_gate.rs, hook_flow.rs, memory_file_permission.rs, permission_input*.rs, permission_responder_race.rs, permission_rules_persistence.rs | not ported (the screen's gate and prompter do their part; hooks, memory-file permission and persistence are not on the screen) |
| zc-core tool/types.rs | + `ToolPermissionRulePolicy`, `ToolRuntimePermissionCapabilityContext`, `ToolRuntimePermissionCapability` |
| zc-tui app_mode.rs, app_mode_command.rs | done (hooks as plain functions) |
| zc-tui app_mode_suggestion_panel.rs | not ported as such: the mode list is drawn by the screen's command panel (title `Modes`, current marked) |
| everything of the first block | as reported then |

## Decisions and deviations (this block)

- The user's yolo is the original's guarded mode, toggled by F5 / `/yolo` / `--yolo`, labelled
  `yolo`; the original's yolo is labelled `Unrestricted`. The mode switch itself is the
  original's.
- "Always allow in this project" grants the whole tool (the user's order); the original grants
  the call's subject (path, command, command prefix). Dangerous commands still ask under it.
- Bash's input row is not cut at 120 cells (see above).
- The memory's reminder is in the requests of its own turn only (later turns are rebuilt without
  it).
- The environment block and date: once per session, as the original.

## Not verified

- No live model, no real terminal (by rule): all checks are painted grids and scripted models.
- F5 and Shift+Tab decoding in a real terminal (zc-term's `F(5)` and `BackTab` are used).
