# Lane t3 status

## BRIEF-4 (2026-12-01): plan review, prompt speed rows, message tools

Parts 1 and 2 accepted by the coordinator (03:37). Part 3 DONE and tested; STOPPED AND REPORTED
after it, as the brief says.

Part 3, SendMessage and ReplyToChannel (2026-12-01):
- What they can do on the screen: NOTHING REAL. The screen has no second agent and no bot
  conversation, so no port is installed: every valid SendMessage call fails with the original's
  `Subagent port is not configured for SendMessage` (configuration_error, not recoverable) and
  every valid ReplyToChannel call with `Channel reply is unavailable`; the model and the row read
  those texts. No mock delivers anything.
- Probe lanes/t3/message_tools_probe.ts: the golden order and definitions (both equal; the one
  non-ASCII character of each description: U+2014 in SendMessage, U+3001 in ReplyToChannel),
  metadata, permission decisions in 7 mode combinations, both handlers without ports and with
  recording ports, 9 SendMessage model texts, 8 ReplyToChannel session cases, the aborted case,
  7 invalid inputs as call-runner.ts validates them (runtime issues passed on).
- zc-core tool/handlers/send_message.rs and reply_to_channel.rs: whole ports (description,
  provider and runtime schemas, entry, handler, SendMessage's model text formatter; ReplyToChannel's
  owner lookup, `conversationInputIntent` before `inputIntent`, non-empty `sourceCommandId`, the
  reply request). tool/types.rs: `ToolExecutionContext::subagent_port` and `topic_resource_port`
  (None in `new`). Tests: send_message 2, reply_to_channel 1 (with test-double ports, zc-core only).
- polybius chat_tools.rs: both registered; offer order now ends `Write, SendMessage,
  ReadSessionContext, ReplyToChannel` (the golden request's: these three are not among the sorted
  known names, so registration order places them). Test
  `send_message_and_reply_to_channel_are_offered_decided_and_refuse_as_the_original`: golden
  definitions, the 6 mode rows of decisions (SendMessage `mode.build.sessionState` in build and
  edit, `mode.yolo` in guarded and yolo, denied in plan mode; ReplyToChannel
  `tool.channelReply.preapproved`, `mode.yolo` in guarded and yolo), both refusals through
  `ChatTools::execute`, 5 invalid-input texts equal to the original's.
- Deviations: (1) a ReplyToChannel part the strict union rejects: the original validates the
  provider schema first (unknown type: `invalid_value` at `parts.0.type`; a text part without
  text passes it and the handler fails with the shortened union error); the screen validates the
  runtime schema only and lists the union's issues (`invalid_union`). Measured on 2 of 7 pinned
  invalid inputs; fixing it needs the executor's JSON Schema validation
  (`validateJsonSchemaValue`, `projectInitialModelValidationIssues`) and errors/error_payload.rs,
  both unported. (2) The original throws plain `Error`s in ReplyToChannel (result type `Error`);
  the port uses `tool_execution_failed` with the same messages. (3) SendMessage passes no model
  and no model override to the port, and both handlers build the trace from the context's trace
  fields (no `traceContext` in the context). (4) ReplyToChannel's output schema is the tool JSON
  Schema of `channel_reply_result_schema`, not `z.toJSONSchema` (not model-visible, not compared).
- Final checks: `x mine -p polybius` 0 diagnostics, whole build 0 errors 0 warnings;
  `x clippy-mine` 0 findings in zc-core and polybius; tests zc-core 160/160, zc-tui 28/28,
  polybius 114/114 (lib 63, agent_loop 4, approval 22, bash_tool 16 (lane t2's), file_tools 3,
  home_file 3, tools 3).

Final checks (after lane t2's files compiled again): `x mine -p polybius` 0 diagnostics, whole
build 0 errors 0 warnings; `x clippy-mine` 0 findings in zc-core, zc-tui, polybius; `x fmt-mine`
applied; tests zc-core 156/156, zc-tui 28/28, zc-adapters 113/113, polybius 110/110 (lib 62,
agent_loop 4, approval 22, bash_tool 13 (lane t2's), file_tools 3, home_file 3, tools 3), 0 failed,
0 ignored. `chat_tools::tests::the_todo_question_and_plan_definitions_are_the_golden_ones` now
expects lane t2's TaskOutput and TaskStop between Skill and TodoRead (the golden request's order).

Part 1, the plan review of ExitPlanMode: DONE and tested.
- A DELIBERATE USE OF THE ORIGINAL'S DESKTOP PATH in the terminal interface: the original's TUI
  approves ExitPlanMode like any tool (one cut line of JSON); the screen asks the question of the
  protocol broker (bootstrap/src/zcode-protocol/interaction-broker.ts
  `requestExitPlanModeApproval`): header "Plan", "Review this implementation plan.", one option
  "Approve" ("Exit plan mode and start implementation."), typed text = feedback, anything else a
  decline; no standing grant.
- Probe lanes/t3/plan_review_probe.ts (runs the broker with a fake protocol context, core's
  turn-control.ts, errors.ts `createPermissionErrorResult`, tool-result.ts, batch-runner.ts
  `executeToolSchedule`): the request params, 11 client answers, 6 v4 answers, 10 settle cases,
  the workflow, automation and terminal controls, the calls after a stop.
- zc-core tool/executor/turn_control.rs: whole port of turn-control.ts (4 functions, 3 texts),
  2 tests. tool/types.rs: `ToolExecutionResult::follow_up_user_input`,
  `ToolExecutionFollowUpUserInput`, `ToolExecutionError::reason_source` (types.ts fields).
- zc-tui app_model.rs: `PlanReviewState`, `PlanReviewChoice`, `ApprovalPrompt::plan_review`
  (the four zc-tui constructions set `None`; app_permission's requester stays the original's).
- polybius chat_approval.rs: the broker's plan path ported (`exit_plan_mode_approval_question`,
  `plan_approval_response_to_broker_result`, `normalizePlanApprovalAnswer`,
  `normalizeAnswerValue`) because zc-bootstrap is not this lane's (REQUESTS item 8);
  `with_plan_review` (ScreenPrompter's queue callback attaches the review to an ExitPlanMode
  prompt), `fit_plan_review`, `plan_view_rows` (terminal rows minus 22, at least 3),
  `plan_review_key` (Up/Down a row, PgUp/PgDn a page, Tab/Shift+Tab switch, typing and paste into
  the feedback, Backspace, Ctrl+U, Enter answers the highlighted choice, an empty feedback only
  hints, Esc declines), the panel (question, plan rows, `plan rows a-b of n` when cut, Approve,
  the feedback field, help row). ScreenPrompter keeps the reason source of a feedback denial
  (`ToolPermissionAnswer::DenyWithFeedback`).
- polybius chat_tools.rs: every permission denial goes through `denied_outcome`
  (createPermissionErrorResult's fields, then `with_plan_exit_denied_turn_stop` and
  `with_workflow_refine_denied_follow_up`, as call-runner.ts); `ToolOutcome` carries
  `turn_control` and `follow_up`.
- polybius chat_agent.rs: after a stopping result the later calls of the step fail with
  `Tool cancelled because a previous tool result requested a turn stop.` and the turn ends
  `Complete` (Stopped when the cancel fired); follow-up inputs (trimmed, non-empty) become
  `PartChange::FollowUp` after the step's results and the loop sends the next request.
  chat_parts.rs `PartKind::FollowUp`: a user message after the tool results, a `real_user` entry
  for the reminder rules; chat_tool_view draws it as the user's band (chat_view `user_rows`).
- chat.rs: draw fits the review; keys and paste go to it while it is the first prompt.
- Not ported: a stop and a follow-up from the same step (two ExitPlanMode calls in one step): the
  original moves the input to the next turn's queue; the screen drops it (named in chat_agent).
  The v4 answer path (`allowOnce`/`allowAlways`/`freeText`) is pinned by the probe but has no
  screen counterpart (the screen answers as the protocol client does).
- Read from source, not run by the probe: the steer of the feedback becomes a plain real user
  message (steering.ts `createRuntimeUserEntry(buildUserContentFromTurn(input))`).
- Tests: zc-core turn_control 2 (`plan_exit_denials_follow_up_or_stop_as_the_original`,
  `workflow_limit_and_terminal_controls_are_the_originals`); polybius chat_approval 2
  (`the_plan_review_answers_as_the_original_broker`: 11 answers; `the_plan_review_scrolls_edits_
  and_answers`: fit 4 of 10 rows at 26 terminal rows and 40 columns, the painted rows and roles,
  scroll, page, Tab, hint, typing, Backspace, Ctrl+U, paste, feedback, approve, typed "approve",
  decline, no review for Write); tests/approval.rs 3 (`plan_mode_is_entered_reminded_approved_
  and_left` now on the review panel; `plan_feedback_reaches_the_model_as_a_user_message`;
  `a_declined_plan_stops_the_turn_and_cancels_the_calls_after_it`: 2 requests only, the Read
  after ExitPlanMode cancelled, both results in the next turn's history).
- Deviations kept: the review's keys, texts of the panel, help row and status lines are the
  screen's (the original's desktop client draws its own); `Feedback - type what the plan should
  change`, `plan rows a-b of n`, `Plan approved.`, `Feedback sent; plan mode stays on.`,
  `Plan declined; the turn stops.`, `Type what the plan should change, or choose Approve.`.
  The feedback is drawn as the user's band inside the reply.
- What to type on a live model: `/mode plan` (or Shift+Tab to plan), ask for a plan; when the
  model calls ExitPlanMode the review appears: arrows/PgUp/PgDn scroll, Enter approves, typing
  then Enter sends feedback (the model revises in the same turn), Esc declines (turn ends).

Part 2, the prompt speed rows (THE COORDINATOR'S DECISION, not a port): DONE.
- chat_state.rs: `PROMPT_RATE_MIN_TOKENS` = 512; `PromptWork { tokens, ms, rate }` with
  `value()` (`136 new in 2.4 s` under 512, else `564.7 tok/s`; `~` marks this side's estimate),
  `pace()` (the time or the rate, where the count is already shown), `time()`;
  `Reply::prompt_work()` from the same sources as before (server progress: new tokens and its
  time; server timings: tokens and rate, time = tokens / rate; else the new tokens over the wait
  until the first event), `prompt_live_work()`; `prompt_speed()` and `prompt_live()` now derive
  from them.
- chat_view.rs: sidebar row `prompt speed` shows `work.value()`; the status row of a finished
  reply (`speeds_label`) `prompt 136 new in 2.4 s  gen ...`; while streaming (`live_badge`) the
  pre-answer forms `prompt 300/400  0.6 s`, `prompt ~100 tokens  1.5 s` and after the first
  piece `prompt <value>`.
- Test `chat_view::tests::prompt_speed_rows_show_count_and_time_under_512_new_tokens` (painted
  140x40 screens): 136 tokens at 136/2.4 tok/s -> sidebar `prompt speed 136 new in 2.4 s`, no
  `tok/s`, status `prompt 136 new in 2.4 s  gen 20.0 tok/s`; 8,848 at 564.72 -> `564.7 tok/s`
  in both; 511 -> `511 new in 1.0 s`; 512 -> `512.0 tok/s`; no timings, 59 new tokens, first
  event at 1.1 s -> `~59 new in 1.1 s`; live progress 300/400 in 0.6 s, 2,000/6,000 in 4 s,
  live estimates of 100 and 1,000 tokens.

## Coordinator's list of 2026-12-01 03:12 (in progress; part 1 accepted as d757650)

1. R10 (done): `ChatSession::stop_background_tasks()` (Escape: `App::interrupt` calls it after
   cancelling the turn) and `ChatSession::shut_down()` (background tasks stopped, then the
   execution port closed; `chat::run` calls it after the loop ends, whether by quit or by a
   terminal error). Test tests/approval.rs
   `escape_and_exit_end_the_process_groups_of_background_commands`: two background tasks per
   case (`run_in_background`; a command over its 300 ms limit), their process groups have live
   members in /proc before, none within 4 s after (3.81 s for both cases). Not covered by a
   test: the key press itself (the App needs a terminal); the handler calls the tested method.
1b. The user's decision of 2026-12-01 (coordinator, 03:12): in yolo mode (the original's
   guarded) a line the shell parser cannot read does not ask; lane t2 removed
   `safety.bash.unread-command`. Lane t3: the doc comments of `SessionGate` and
   `bash_runtime_capability` no longer mention it; `the_four_modes_decide_as_the_original` gained
   two rows pinned by lanes/t3/bash_rules_probe.ts (`rm -rf "build`, unterminated quote:
   guarded `allow` by `mode.yolo`, build `ask mode.build.highRisk`). No help or status text
   promised a question for such lines ("dangerous commands still ask" stays true for the lines
   the parser reads). The only test expecting the old rule is lane t2's tests/bash_tool.rs.
2. Plan approval panel: NOT STARTED (stopped for context). Findings to build on:
   - The original's terminal UI has no plan review: tui/src/app-approval.ts
     `previewPermissionInput` shows `JSON.stringify(input)` cut at 120 cells
     (app-approval-panel.tsx `APPROVAL_PREVIEW_MAX_CELLS`), which is what the screen shows now.
   - The plan review is the protocol broker's (bootstrap/src/zcode-protocol/interaction-broker.ts
     `requestExitPlanModeApproval`): the input goes along as `input` (its `plan` field), one
     question "Review this implementation plan." with header "Plan" and one option "Approve"
     ("Exit plan mode and start implementation."), free text as feedback, anything else a
     decline. No standing grant: v4 maps both `allowOnce` and `allowAlways` to the approval.
   - Results (`planApprovalResponseToBrokerResult`): approve = allow; feedback = deny with
     `reason: <feedback>`, `reasonSource: "plan_approval_feedback"`; decline = deny.
   - Core (tool/executor/turn-control.ts `withPlanExitDeniedTurnStop`, errors.ts): in plan mode a
     feedback deny gives the model `EXIT_PLAN_DENIED_BY_USER_MESSAGE` and the feedback becomes a
     follow-up user message (`followUpUserInput`, steer); a plain deny stops the turn after the
     result (`turnControl.reason = "plan_exit_denied"`, `stopTurnAfterResult`).
   - To pin by probe before building: the two message constants, the broker's
     permission options for ExitPlanMode, and what the screen's turn loop does with a stopped
     turn and a follow-up input.
3. Prompt speed rows: NOT STARTED.
4. SendMessage, ReplyToChannel: NOT STARTED.

## BRIEF-3 part 1 (2026-12-01, done and reported: Skill, R5b, R8, the /mode gap)

Final checks: `x mine -p polybius` 0 diagnostics (whole build 0 errors, 0 warnings);
`x clippy-mine` 0 findings in zc-adapters, zc-core, polybius; `x fmt-mine` applied; tests
zc-adapters 113/113, zc-core 143/143, zc-tui 28/28, polybius 104/104 (0 failed, 0 ignored).

The /mode gap (done): `chat_view::command_panel` sizes its name column to the longest listed
name plus 2 columns, at least 9 (the `/` list's field, which leaves 2 after `/memory`), so the
`/` list paints as before and every mode description starts 2 columns after `/mode guarded`.
Test: `chat_view::tests::the_mode_list_the_input_title_and_the_sidebar_show_the_mode` at 110
columns (each mode row `<name padded to 15><description>`, `/mode guarded  yolo: Full`,
`/clear   clear the conversation`, `> /memory  `). Deviation kept: the original's mode panel
right-aligns the description after a flexible gap (app-mode-suggestion-panel.tsx); the brief
asks for the `/` list's column, which this is.

Predecessor's half-written files, decided per file:
- KEPT as left: zc-adapters skills/roots.rs, skills/scan.rs (line by line equal to roots.ts,
  scan.ts), zc-core tool/handlers/skill.rs (handler, entry, test), tool/types.rs
  (`ToolExecutionContext::skill_port`), chat_tools.rs doc comments (R5b already corrected).
- KEPT AND REPAIRED: zc-adapters skills/index.rs: a lone quote scalar (`description: '`) is
  empty as in `slice(1, -1)` (was accepted as `'`); a root's namespace name wins over the plugin
  alias (spread last); an empty plugin id is left out; the test fixture no longer falls back to
  `std::env::temp_dir` (/tmp); `localeCompare` is a 95-entry ICU table pinned by
  lanes/t3/skill_order_probe.ts (was code-point order of punctuation: `a-b` before `a_b`,
  `a.b` before `a:b`, both wrong). Same table in zc-core context/sections/skills.rs.
- Probe lanes/t3/skill_probe.ts extended (fixture lanes/t3/scratch/skills-fixture gained
  project/.zcode/skills/quoted, plugin/.zcode-plugin/plugin.json, plugin/skills/delta):
  `plugin` lines, `decide` lines (Skill allowed in all seven mode combinations:
  mode.build.readOnly, mode.plan.readOnly, mode.yolo).
- Screen (done, tested: chat_tools `skill_is_decided_as_the_original`, golden definition and
  offer order in `the_todo_question_and_plan_definitions_are_the_golden_ones`; tests/approval.rs
  `skill_lists_and_loads_the_skills_of_a_scratch_home`, `skill_without_a_port_fails_as_the_original`):
  `ChatSession::skills` / `skill_outcome`,
  `with_skills(port)` (discovers in the start directory; `reset()` discovers again),
  `discover_skills_for_context` (failure: empty outcome plus `skill_scan_failed`),
  `PrefixInput::skills` into `ContextBuilderConfig::skills`; chat.rs starts the screen with
  `NodeSkillAdapter` over the real home; `ChatSession::new` has no skills (no test reads the
  user's skill directories); ChatTools registers `skill_tool_entry()` and gives every call
  `skill_port`.
- R8: not hooked up, by the user's order (tool-wide "always allow").
- Offer order now: AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Glob, Grep, Read,
  Skill, TodoRead, TodoWrite, WebFetch, Write, ReadSessionContext (then the memory tools).
- Requests 6 (SkillMetadata key order, zc-contracts) and 7 (one shared ICU collation helper) in
  lanes/t3/REQUESTS.md.
- Not ported (named in the module texts): `recordSkillTelemetryMetadata` (no telemetry);
  the trace context of the discovery; node's error texts for file errors (the port gives the
  operating system's); ICU's placement of accented letters (non-ASCII sorts after ASCII).
- Not verified: a live model calling Skill on the real screen (no rack, by rule); the user's
  real skill directories were never read by any test.
- Next: part 2 (SendMessage, ReplyToChannel) only after the coordinator answers.

## BRIEF-2 Block B, first part (2026-11-30, done and reported; WebFetch and ReadSessionContext)

Final checks: `x mine` 0 diagnostics in zc-core, zc-tui, zc-adapters, polybius (whole build 0);
`x clippy-mine` 0 findings; tests zc-core 139/139, zc-tui 28/28, zc-adapters 108/108,
polybius 100/100.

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
