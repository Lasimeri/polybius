# Lane t3 status

## BRIEF-7 (2026-12-01): saved sessions on the screen (parts 1 and 2 DONE)

What the screen does now: every turn of the screen's own session is written into ZCodium's
session database (`~/.zcodium/cli/db/db.sqlite`, the `ZCODE_` variables move it) through lane
t2's `chat_store`, in the original's write order; `--resume ID`, `--continue`/`-c`, `/resume`,
`/resume <id>`, `/continue [<id>]` reopen a saved session (transcript, todos in the sidebar,
mode and plan flag); `/new` (alias `/clear`) starts a new session with the original's answer.
`--no-save` or `POLYBIUS_SAVE=off` turns saving off (the screen then behaves as before). A
database that cannot be opened or a write that fails gives ONE error notice, the run goes on
unsaved.

Part 1 (R15 A to E):
- chat.rs: options `resume`, `continue_session`, `save` (`--resume ID`, `--continue`/`-c`,
  `--no-save`, `POLYBIUS_SAVE=off`); both resume flags: `RESUME_CONTINUE_CONFLICT`; a resume
  flag with saving off: `RESUME_NEEDS_SAVE` (own text). USAGE updated. `run()` opens the store
  before the terminal (`open_start_store`, never in a test) and resolves `--resume`/`--continue`
  (`start_session`, testable); a missing session is the original's text on stderr, exit 1.
- chat_session.rs: `todos: Arc<dyn ToolSessionStore>`, `store: Option<ScreenStore>` (None in
  `new` and `child`), `with_store`, `facts`, `store_notice` slot (`keep_store_notice`,
  `take_store_notice`), `record_model`, `restore_mode`, `reopen`. `apply_mode` writes the
  execution state before switching (all mode paths: Shift+Tab, /mode, /yolo, F5, Enter/Exit
  PlanMode).
- chat_agent.rs: `Saver` (one `TurnRecorder` per turn, opened from `session.store` inside the
  loop; see deviations): prompt or idle notice first, each reminder as applied, step start
  before each request, reasoning/text parts at their end with wall times of first and last
  piece, tool pending at the stream's tool call, running before `execute`, settled after it,
  step finish after the step's results (only when the stream's FinishStep came), follow-ups
  after it, turn end (Completed / Interrupted with what streamed / Failed without the open
  part). Store notices are posted as `NetEvent::Notice { error: true }` before `Ended`.
- chat_tools.rs: `ToolOutcome.execution` on every path (`failed_execution` public for the
  loop's own refusals); success: handler output plus the formatter's model content; failures:
  error message = row text, model content = what the model read when it differs; times around
  the handler.
- chat_client.rs / chat_state.rs: `NetEvent::Notice` has `error`; a notice that arrives while
  a reply streams is held (`Conversation::held_notices`) and shown when the reply ends (before,
  a `/memory` answer during a turn orphaned the turn's later events).

Part 2 (R15 F, G, R-AGENT-2):
- `Conversation::restore(items, row)` rebuilds each reply's PartList in the live step order
  (first step start opens nothing; after a step finish the next reminder or step start opens
  the next step; tool rows from `ChatTools::new_call` with their end state; an empty completed
  result gets the screen's `(<tool> completed with no output)`).
- chat.rs `reopen_session` (clear, `session.reopen(id)`, restore, todos, mode, agent listing,
  reminder history rebuilt from the restored items, answer `format_resume_result`);
  `session_command` for `/new`, `/clear`, `/resume`, `/continue`; `/model ID` writes the model
  entry; failed writes outside a turn are shown on the next idle frame; on quit the screen waits
  up to 3 s for a stopped turn to write its interrupted end. COMMANDS: 13 entries.

Tests (new): agent_loop.rs `sessions::` (scratch database beside the test executable):
`a_turn_with_tool_calls_is_saved_in_the_originals_order` (3 messages, parts [StepStarted,
Reasoning, Text, Tool, Tool, StepFinished, StepStarted, Text, StepFinished], each tool state =
what the model read in request 2, todo, mode, model, directory),
`read_session_context_finds_the_session_once_its_first_prompt_is_saved` (saved: zc-core's
`SAVED_SESSION_NOT_READABLE`, i.e. found; unsaved: not found),
`escape_leaves_what_streamed_and_the_interrupted_outcome` (pinned escape_stream shape,
`Turn was cancelled.`, last_outcome `interrupted`),
`a_failing_store_gives_one_notice_and_the_turns_complete` (session table dropped by a second
connection: one `Saving this session stopped: ...` notice after the reply, still one after a
second turn), `a_reopened_session_paints_the_transcript_and_sends_the_same_history` (history,
todos, agent listing, reminder history equal; painted screen equal except the status row; the
next turn's first request body equal byte for byte), `the_session_commands_answer_as_the_original`,
`mode_switches_are_written_once_the_session_row_exists` (pinned by lanes/t3/session_mode_probe.ts),
`resume_and_continue_at_start_find_the_saved_session`; chat.rs
`the_session_options_resume_continue_and_the_save_switch`. Updated: four chat_view panel tests
(13 commands; `/clear` row text; name column 11 with `/continue`).

Counts (2026-12-01, `ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): polybius 147 passed
(lib 78, agent_loop 18, approval 23, bash_tool 19, file_tools 3, home_file 3, tools 3), 0
failed; zc-core 176 passed, 0 failed (no zc-core file changed). Clippy (`clippy-mine -p
polybius`): 0 findings. After the run `~/.zcodium/cli/db` does not exist.

Decisions and deviations:
- The recorder is opened inside `chat_agent` from `session.store` (one per turn), not passed
  as a `TurnSpec` field (R15 D): lane t2's tests/bash_tool.rs builds `TurnSpec` as a struct
  literal, a new field would break a file this lane may not touch. Same effect: one recorder
  per turn of the screen's session, none for subagents and tests.
- R15 F's expected value was `(Plan, true)` after `/mode plan`; the original writes
  `{"mode":"build","planEnabled":true}` (probe), the test pins that.
- R-AGENT-2: the store does not save the agent listing reminder (`TurnRecorder::reminder`
  writes only `todo_reminder` and `task_notification`). The screen rebuilds it on reopen: the
  current listing counted as announced and its reminder put in front of the first reply's first
  step. Exact while the built-in agent types do not change between runs (no `.zcode/agents`).
- Calls cancelled by Escape before they ran are not settled (R15 D9); they reopen as
  interrupted with an empty result where the live model read `Tool execution cancelled`. Calls
  refused after a turn-stopping result are settled with `TOOL_CANCELLED_AFTER_TURN_STOP`.
- A Bash failure the screen marks as an error result (`is_error`) is a completed state in the
  store (success true), so it reopens as a normal result (same text).
- Not saved (so a reopened session lacks them): `runtime_mode` and `plan_mode_exit` reminders
  (the original keeps them in memory), output-token continuation prompts, the status row's
  speed and context size, the Write/Edit diffs (R17).
- `/retry` truncates the transcript and sends again: the store keeps the earlier attempt too.
- A reopened session's mode wins over `--mode`/`--yolo` given with `--resume`/`--continue`.
- `/new` with an argument answers `Usage: /new` as a normal notice (the original's response).
- Bare `/resume` lists as a notice (no selection panel, coordinator's decision).

Not verified: a live model run; a store on a full disk or read-only directory at start (the
open-failure notice path is not reachable from a test without the real environment); the
quit wait with a long-running Bash call.

## BRIEF-6 (2026-12-01): the Agent tool, stage 1 (foreground subagents)

### Part 1: zc-core (DONE)

Files (all whole ports unless named): tool/handlers/agent.rs (Agent and Task entries, provider
description with the workflow gate, `formatAgentOutputForModel`, handler), tool/compat.rs,
tool/tool_visibility.rs, subagent/general_purpose.rs, explore.rs, explore_tools.rs, profile.rs,
definitions.rs, tool_policy.rs, interaction_origin.rs, listing.rs, system_prompt.rs,
context_builder.rs, agent/agent_listing_metadata.rs, runtime/helpers/agent_listing.rs (partial),
runtime/helpers/subagent_interaction_broker.rs. context/sections/skills.rs: `locale_compare` is
now `pub(crate)` (the listing sorts profile names with the pinned ICU order).

Probe: lanes/t3/agent_texts_probe.ts (`./x js lanes/t3/agent_texts_probe.ts`) calls the
original's functions with fixed inputs and writes lanes/t3/agent_texts.json (non-ASCII as JSON
escapes); the tests read that file (`subagent::context_builder::agent_texts_fixture`). The agent
listing is compared with the golden first request itself.

Tests: 16 new in zc-core (all pass): the child's context for general-purpose (instructions,
date, model), Explore, an empty prompt (system messages, meta bodies, section counts); the
prompts, notes and environment block; the six result texts; both descriptions, Task alias,
metadata, permission, cancellation text; handler without port and through a recording port;
golden listing, sent once, delta of added and removed types; profile replacement in place;
delta parsing; stacked brokers; tool filters; compat aliases. Clippy: 0 in lane files.

Deviations and not ported (part 1):
- `subagent/listing.rs`: the history is not the runtime's `RuntimeMessageEntry` list
  (agent/message_history.rs is not ported); the caller hands the announced deltas.
- `runtime/helpers/agent_listing.rs`: `collectRuntimeAgentListing` takes the definitions and the
  search switch (no `AgentRuntimeInternal`); `appendRuntimeAgentListing` NOT PORTED (needs the
  runtime's session store); the screen does it in its turn loop.
- `SubagentContextBuilder` is its own struct (no class inheritance): `build`, `set_env_info`,
  `base_config`.
- The system prompt's model is the context builder's `ContextModel`.
- Agent handler: launch options carry no model or override (the context has the tool model
  port, not the contracts' `Model`).
- Correction of the design's F3: the broker rewrites `sessionId` to the PARENT's session
  (subagent-interaction-broker.ts); probe A's `permission.sessionId.isChild` only tested that the
  id contains "agent", which the parent's id `sess_agent-probe-a` also does.

### Part 2: polybius (DONE; seams in lanes/t3/API.md section 6c)

What the screen does now: the model is offered Agent first (golden definition); the first
request lists the agent types (`agent_listing_delta` reminder in front of the prompt, once per
session; `/clear` lists again). An Agent call runs a foreground child: its own session
(`sess_subagent_<agentId>`), the parent's mode, shared permission service and project rules,
memory off, own command ports; the child's tools are the parent's minus Agent, SendMessage,
EnterPlanMode, ExitPlanMode (Explore: its allowed tools); its request is the subagent context
(system: CLI prefix + profile prompt + notes + environment; the skill listing; the context
prefix with the home instructions for general-purpose) and the prompt. The child's rows stay
out of the transcript; the Agent row shows the call and its result. A child's approval appears
on the same panel with the row `Agent general-purpose: <description>` first. The sidebar shows
`Subagents (n)` (running count, two rows per running child, `Ended (n)` folded) once a child
ran. Escape during a child aborts the child's request; the Agent call fails with `Agent was
cancelled before the subagent returned findings or background launch completed`; the parent
turn stops with no further request; the child's background commands are stopped. The registry
task `local_agent` goes running, then completed (output, usage) or failed (error). The queue
hint reads `Submitted when the current turn ends.`.

Tests (new): agent_loop.rs `subagents::a_foreground_agent_reads_a_file_and_answers` (child
request: whole system message equal to CLI prefix + general-purpose prompt + notes + environment
from the pinned zc-core functions, context prefix, prompt, no listing; child tools; parent reads
`<answer>\nagentId: ... \n<usage>subagent_tokens: 35\ntool_uses: 1\nduration_ms: N</usage>`;
transcript holds only the Agent row; sidebar `Subagents (0)`, `Ended (1)`; registry completed
with usage), `subagents::escape_during_a_child_aborts_its_request_and_stops_the_parent`
(registry running while the child waits, then Stopped, 2 requests in all, Agent row failed with
the cancellation text, registry failed `Turn was cancelled.`),
`subagents::run_in_background_is_refused_with_a_plain_text`; approval.rs
`a_childs_bash_call_asks_on_the_parent_panel_with_its_origin` (painted panel: origin row above
the command; denied, so no process; the child reads `Denied in TUI`); chat_tools
`the_agent_definition_is_the_golden_one`; chat_subagent `a_childs_tools_drop_the_subagent_and_
plan_tools`, `agent_types_resolve_as_the_original_resolves_them` (unknown and loose type pinned
by lanes/t3/agent_probe.ts scenario D; the ambiguous text is read from runner.ts, not probed).
Updated: three agent_loop tests (the listing reminder now precedes the first prompt), the queue
panel test (hint).

Counts (2026-12-01, `ZC_LANE=t3 ./x test -p <crate> --no-fail-fast`): polybius 136 passed
(lib 77, agent_loop 10, approval 23, bash_tool 17, file_tools 3, home_file 3, tools 3), 0
failed; zc-core 176 passed, 0 failed. Clippy (`clippy-mine`) 0 findings in lane files for both.

Decisions and deviations (part 2):
- `run_in_background: true` (and a profile with `background: true`) is refused with the plain
  text `BACKGROUND_NOT_BUILT` ("Background agents are not available in this version of the chat
  screen yet. Run this agent in the foreground (without run_in_background)."): the original's
  only refusal of a background launch speaks of idle-time tasks, which would mislead the model.
- D1 origin row on the approval panel (not on the question panel: a child's AskUserQuestion
  shows no origin yet).
- A failed child reports its own error text to the parent's model (the original wraps it as
  `Explore subagent failed` with the error as cause).
- Profile names are matched without NFKC (no normalizer ported; built-in names are ASCII).
- A completed or failed child's background commands keep running (as the original) but are
  adopted by the parent session, so Escape and exit stop them (R10); a cancelled child's are
  stopped at once (as the original).
- The sidebar section appears only after the first child (keeps the sidebar unchanged before).
- The child's usage is the sum of the endpoint's prompt+completion tokens per request
  (`subagent_tokens` absent when the endpoint reports none, as the original).
- Not built in stage 1: background agents, TaskOutput/TaskStop on agent tasks, SendMessage
  delivery, RespondToCoordinator, resume, the child view, `.zcode/agents` profiles, per-profile
  model, the idle watchdog, the output and metadata files under `~/.zcodium/cli/agents`.

Live check (coordinator): ask the model "Use an Explore agent to find where the queue hint is
defined." The Agent row appears, the sidebar shows `Subagents (1)` while it runs, then
`Ended (1)`; a general-purpose agent asked to create a file shows its Bash or Write approval
with `Agent general-purpose: <description>` on top.

Not verified: a live model run; a child's AskUserQuestion; a child's background command
outliving the child (adoption path is untested).

## BRIEF-5 part 3 (2026-12-01): the Agent tool, DESIGN ONLY (no Agent code written)

Probe: lanes/t3/agent_probe.ts, the real bootstrap app with a scripted model and the CLI's
permission broker (run: `HOME=<scratch> ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t3/agent_probe.ts`). A: foreground general-purpose agent whose child asks for Bash. B:
Escape while the child waits on its model. C: `run_in_background`. Facts marked (probe X) were
measured there, the rest read in the named source.

### Facts that decide the design

F1 Model-visible texts.
- The definition is in ref/golden/req-001.json; Agent is the first offered tool (probe A
  `A.parent.tools`: Agent, AskUserQuestion, Bash, ... the golden order).
- The parent's first request carries the agent listing reminder `Available agent types for the
  Agent tool:` with `- Explore: ...` and `- general-purpose: ...` and the closing line about
  launching agents in one message (golden req-001). It is a delta listing
  (runtime/helpers/agent-listing.ts, subagent/listing.ts, source `agent_listing_delta`): persisted
  once, sent again only when the definitions change; committed before the plan mode exit notice
  (turn-loop.ts line 133). The screen does not send it now; it must come with the tool.
- Result texts (`formatAgentOutputForModel`, probe A): `<child text>\nagentId: <id> (use
  SendMessage with to: '<id>' to continue this agent)\n<usage>subagent_tokens: N\ntool_uses:
  N\nduration_ms: N</usage>`; empty child text: `(Subagent completed but returned no output.)`;
  background launch (probe C): `Async agent launched successfully.` + the id line `(internal ID -
  do not mention to user. ...)` + notified line + (caller has Read or Bash) the no-duplicate line,
  `output_file: <path>` and the do-not-tail line. Cancelled: `Agent was cancelled before the
  subagent returned findings or background launch completed`. No port: `SubagentPort is not
  configured for Agent tool`.

F2 What starts. A whole child `AgentRuntime` (runtime/methods/subagent.ts
`createDefaultSubagentPort.runExploreAgent`): its own session (`sess_subagent_<agentId>`), its
own history and turn loop, `executeTurn(prompt)` with `inputSource: "subagent"`,
`inputPresentation: "coordinator_input"`; its events go to its own session and are relayed.
- Profiles (subagent/profile.ts): built-in `general-purpose` (tools `*`, the general-purpose
  prompt, AGENTS.md/user instructions injected) and `Explore` (tools Bash Glob Grep Read WebFetch
  WebSearch TodoWrite, the explore tool set and `buildExploreAgentPrompt`, no instructions);
  `.zcode/agents/*.md` profiles override by name. Default type general-purpose.
- Child tool set (probe A `A.child.tools`): the parent's tools minus Agent, SendMessage,
  EnterPlanMode, ExitPlanMode, plus `RespondToCoordinator`; the child has no subagents
  (`subagents.enabled: false`).
- Child request (probe A): two system messages (the ZCode system prompt, then `\nYou are an
  agent for ZCode CLI. ...`), then user reminders (skills listing, the user instructions block),
  then the prompt as the last user message. No agent listing.
- Mode: the parent's (plan when plan is on), changed only by a profile's `permissionMode`
  (`resolveSubagentPermissionMode`); the child SHARES the parent's permission service (session
  grants and rules apply to it). Model: the profile's selection, else the parent's model. Working
  directory: the parent's at the call.
- `maxTurns` is set (`?? 4`) but nothing in core/src reads it (grep): the child runs until it
  answers without tool calls. Idle watchdog 600,000 ms (`DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS`);
  `autoBackgroundMs` is not set by the CLI (no automatic move to the background).

F3 Approvals (probe A with the CLI broker). The child's question goes through the parent's
broker wrapped with `origin: {kind: "subagent", agentId, agentType, childSessionId, childTurnId,
description, parentSessionId, parentToolCallId, parentTurnId}`, `sessionId` = the child's, `mode`
= the child's. The CLI hands every broker request to the CURRENT turn's approval handler
(cli tui-prompt-handler.ts `activeRequestPermission`); with none (no parent turn running) it
answers deny `No interactive approval handler configured for <tool>`. The TUI's approval panel
does not show the origin (nothing in app-permission.ts / app-approval-panel.tsx). Permission
events appear on both sessions.

F4 Rows. The parent transcript shows only the Agent tool row (zc-tui app_tool_transcript.rs
already has `agentDetails`: description, subagent_type, `background: true`, prompt preview) and
its result. Child events and the mirrored child tool events (`payload.source == "subagent"`) are
kept out of the main transcript (tui app-session-event-handler.ts `isMainSessionEvent`); they feed
the sidebar section `Subagents (n running)` (app-sidebar-subagents.tsx: two rows per agent,
ended list folded) and the read-only `SubagentView` (the child's transcript in place of the main
one, a back row), both from the session store (`readSubagents`, `readSubagentTranscript`).

F5 Escape (probe B). Foreground: the Agent call's cancel is the parent turn's; it aborts the
child's model request (`B.child.aborted true`), the parent turn ends `Turn was cancelled.`, no
further parent request. A background agent is detached from the parent's signal
(`taskAbort.detachParent`): Escape does not stop it; TaskStop does. A cancelled child also
cancels its own background tasks; any ended child seals its notices.

F6 SendMessage (subagent/runner.ts `sendMessageToLocalAgent`): `to` is an agentId, a registry
task of type `local_agent`. Running: `task.messageSink.send` (steers the child's active turn,
subagent/message-steering.ts) else `registry.queueMessage`. Ended: the child is resumed from the
session store (its persisted messages) as a background run with the message. Unknown: `No active
local_agent task found for target <to>.`

F7 Task registry (lane t2's crates/zc-core/src/runtime_task/registry.rs already has what is
needed: `LocalAgent`, `message_sink`, `queue_message`, `drain_messages`, `request_background`,
`wait_for_background_request`, `wait_for_terminal`). Every launch registers a `local_agent` task
(foreground `isBackgrounded: false`), updated to completed / failed / killed with output and
usage; TaskOutput and TaskStop act on it; the notice of a background agent (probe C) is the
same `<task-notification>` form with `<summary>Agent general-purpose task &quot;Look
around&quot; completed.</summary>`, `<result>...</result>` and `<usage><subagent_tokens>2
</subagent_tokens><tool_uses>0</tool_uses><duration_ms>42</duration_ms></usage>`, delivered as
the idle notice turn (the R14 path). Output files under `~/.zcodium/cli/agents/<session>/
<agentId>/output.txt` (probe C, HOME-based).

### The screen's shape for it

- A child = one more `chat_agent::turn_loop` run (the screen has no ported AgentRuntime) on a
  child `ChatTools` over a child `ChatSession`: own session id, todos, reminder history, plan
  flag; mode copied from the parent at launch; the parent's `project_permission` shared (F2);
  memory off; own `ExecPorts` (lane t2's `ports_with` with the same options: own task registry,
  tracker and notice queue, so the child's background Bash notices reach the child's loop through
  the R14 mid-turn path and never the parent).
- The screen's `SubagentPort` (zc-contracts interfaces/subagent_port.rs already has the trait:
  launch, run, start, get_task, background_task, wait_for_task, stop_task, send_message),
  installed as `ToolExecutionContext::subagent_port` for the parent's tools only.
- Approvals: the child's `ChatTools` gets the parent turn's `ScreenPrompter` (same panel, same
  queue) with the origin attached; the panel adds one origin row (DEVIATION, see D1).
- Rows: the Agent tool row as every tool row; nothing of the child in the main transcript
  (faithful); the sidebar's running list in stage 1, the child view in stage 4.

### Decisions for the coordinator

- D1 Approval origin row (`Agent general-purpose: Make a file`) on the panel for a child's
  question: the original TUI does not show it, so the user cannot tell whose question it is.
  Proposed: show it.
- D2 A background child that asks while no parent turn runs: the original CLI denies
  (`No interactive approval handler configured for Bash`). Proposed: faithful deny in stage 2;
  asking on an idle screen is a separate feature.
- D3 Escape and exit with background agents: the original leaves them running; the screen's R10
  rule stops background Bash on both. Proposed: the same R10 rule for background agents (stage 2).
- D4 XKS memory for children: off (they are not the user's conversation).
- D5 `maxTurns`: not ported (no reader in the original).

### Staged build plan

Stage 1 (smallest faithful, visible): a foreground Agent with the two built-in profiles.
- zc-core, lane t3: tool/handlers/agent.rs (whole: description, schemas, formatter, handler,
  entry; golden-compared), subagent/general_purpose.rs, explore.rs, explore_tools.rs, profile.rs
  (built-ins and `normalizeAgentProfiles`; markdown profiles named as not ported), listing.rs +
  runtime/helpers/agent_listing.rs (the delta listing; must equal golden req-001),
  system_prompt.rs + context_builder.rs (the child's prompt; pinned by a probe of the child's full
  request), tool_policy.rs (child tool filter), interaction_origin.rs,
  runtime/helpers/subagent_interaction_broker.rs (origin on the request).
- polybius, lane t3: chat_tools.rs (register Agent first in the offer order, install the port,
  the child filter), chat_session.rs (`ChatSession::child`), chat_agent.rs (listing reminder,
  child turn entry), chat_approval.rs (origin row, D1), chat_view.rs (sidebar `Subagents (n)`).
  NEW FILE REQUESTED: `crates/polybius/src/chat_subagent.rs` (the screen's SubagentPort: launch,
  run, registry task, result output) - needs `pub mod` in lib.rs and the manifest (coordinator).
- Lane t2: none required; the registry's `register`/`update`/`get` suffice.
- Tests: golden definition and listing, result texts from the probe, a child turn on the
  scripted model (child request pinned), a child approval with origin, Escape mid-child, the
  child's tool set, the registry task's states.

Stage 2: `run_in_background` (port.start, async launch text, the notice through the screen's
notice queue), TaskOutput/TaskStop on agent tasks, D2 and D3. Lane t2 request then: an entry to
queue a non-Bash notice into the session's notice queue and `ExecPorts` sealing of a child's
notices at its end; TaskStop's route to `SubagentPort::stop_task` for `local_agent` tasks.

Stage 3: SendMessage delivery (message sink steering a running child: subagent/
message_steering.rs) and resume of an ended child (its history from this screen run or lane t2's
chat_store.rs once saved sessions exist); RespondToCoordinator (child to parent messages, drained
like notices).

Stage 4: the SubagentView (zc-tui app_subagents.rs, app_subagent_transcript.rs,
app_subagent_view.rs, app_sidebar_subagents.rs, app_subagent_events.rs: lane t3), `.zcode/agents`
profiles, per-profile model.

Ownership: zc-core subagent/*, tool/handlers/agent.rs, runtime/methods/subagent.rs,
runtime/helpers/{agent_listing, subagent_interaction_broker, subagent_selection,
child_client_ports}.rs and the zc-tui subagent files are on lane t3's list (all one-line
skeletons now); zc-contracts tools/agent.rs (287 lines) and interfaces/subagent_port.rs are
ported (lanes q1/o5/q3); the registry is lane t2's.

## BRIEF-5 (2026-12-01): completion notices, two screen repairs, the Agent design

Part 1, R14 (completion notices of background commands): DONE and tested.
- Probe lanes/t3/notice_probe.ts (the original's `buildProviderRequestMessages`, mid-conversation
  system messages off and on, plus the reminder rules): mid-turn the order is tool results,
  steered input (plan feedback), each notice as its own user message, then the step's other
  reminders; in an idle notice turn the turn's first reminders FOLLOW the notice (a presented
  input stops the attachment bubbling, `idle.notice.reminders.mcs=false`), unlike a real prompt,
  where they go in front of it. A notice entry has metadata `{source: legacy_synthetic,
  inputPresentation: task_notification(_steer)}`: neither a real user turn for the plan reminder
  (`plan.after.reminder.then.5.notices` false, 5 prompts true, 4 prompts false) nor an assistant
  turn for the TodoWrite reminder.
- Lane t2's two checks: (1) filed as a synthetic user message (`Message { User,
  "legacy_synthetic" }`), not as an attachment; both are equal for the two rules the screen has.
  (2) The screen sends no mid-conversation system messages: the original reads
  `model.properties.supportsMidConversationSystem` (the built-in catalogue, no entry for the
  screen's endpoint) or `config.midConversationSystem.mode == "force"` (not on the screen).
- chat_parts.rs: `TASK_NOTIFICATION_SOURCE`, `ReminderPart::history_entry`,
  `notice_history_entry`, `notice_message`; `reminder_entries` files notices as synthetic users.
- chat_agent.rs: `TurnInput { Prompt, TaskNotice }`, `run_notice_turn`, `spawn_notice_turn`
  (TurnSpec unchanged: lane t2's tests build it). At the loop top, when `record.step > 1`
  (a request was sent) and no cut answer is continued, `exec.take_background_task_notices()`
  become `ReminderPart`s of source `task_notification` in front of the step's other reminders
  (the rules see them before deciding the others). A notice turn: no memory recall and no memory
  record of its input (its thoughts, calls and answers are recorded as in any turn), its first
  reminders after the notice, its history entry synthetic.
- chat_state.rs: `Item::TaskNotice(body)` (not drawn; in `history_messages` the notice message,
  then its reply's first reminders), `Conversation::begin_notice_turn`.
- chat_client.rs: `NetEvent::TaskNotice` (the wake). chat_view.rs: draws nothing for it.
- chat.rs: `install_notice_wake(session, tx)` (App::new), `begin_idle_notice_turn(chat, session,
  prefix)` (no turn runs and a batch is queued: opens the notice turn), `turn_prefix(...)` (the
  prefix code start_turn had). App: `notice_due` set by the wake and by every `Ended`; when no
  turn streams and a model is known, `deliver_notices` starts the turn (`launch`, shared with
  `start_turn`). Without a model the notices stay queued.
- Tests (tests/agent_loop.rs, module `notices`, scripted model whose answers can wait for the
  wake; workspace commands wait for a file the model's script creates, so the order is fixed):
  `a_notice_that_comes_during_a_turn_is_read_before_the_next_request` (request 3 ends: assistant,
  tool `next`, the exact notice message, the plan mode exit reminder; request 2 has none; one
  notice part in the screen's copy, none painted; reminder history 1 real user, 1 synthetic;
  nothing left for the idle delivery), `a_notice_that_comes_while_no_turn_runs_starts_a_turn_by_
  itself` (the wake arrives in the turn mailbox after the turn; `begin_idle_notice_turn` opens
  turn 2: items User, Reply, TaskNotice, Reply; its request ends answer, notice, plan reminder;
  `run it` painted once; delivered once), `a_command_stopped_by_task_stop_sends_its_notice_once`
  (process group gone from /proc within 4 s; one `killed` notice "was stopped" after the TaskStop
  result; one wake, none in the 300 ms after; nothing left). 3/3 passed in 5 of 5 runs, 1.60 to
  1.62 s per run.
- Not covered by a test: the App's event loop itself (it needs a terminal); it calls the tested
  `begin_idle_notice_turn` and `run_notice_turn` (through `spawn_notice_turn`).
- Deviations: `/retry` truncates at the last user prompt, so a notice turn after it is dropped
  with its notice (the original has no `/retry`).

Part 2a, the plan feedback on two rows: DONE and tested.
- Cause: not one item drawn twice. Row 1 was the ExitPlanMode tool row: its error text is the
  result's `error.message`, which the original keeps as the feedback (turn-control.ts
  `withPlanExitDeniedTurnStop` sets only `followUpUserInput` and `modelContent`; the original
  TUI draws `payload.error.message`, app-tool-transcript.ts `eventErrorMessage`). Row 2 was the
  follow-up user band. Shown by the test before the fix: the row held `Use smaller steps.`.
- Fix (chat_tools.rs `denied_outcome`): when a denial hands user input on as a follow-up, the
  row shows the model's text (`The plan was not approved by the user.`), the feedback stays on
  the user's band. DEVIATION from the original TUI's row rule, for this case only (the original
  TUI has no plan review, the desktop path draws its own).
- Test `plan_feedback_reaches_the_model_as_a_user_message`: row error is the model text, the
  painted screen holds `Use smaller steps.` on exactly 1 row, row before band before answer.

Part 2b, Enter while a turn runs: DONE and tested. STOPPED AND REPORTED after it (brief).
- Cause on the screen: `submit` flashed `the model is still answering: esc interrupts it` and
  kept the text; the flash was the only sign.
- The original, read (tui app-submit.ts `submitDuringActiveTurn`, cli tui-prompt-handler.ts,
  bootstrap input-facade.ts `sendInput`, core prompt-admission.ts `admitPrompt`, steering.ts
  `steerTurn`, tui app-events.ts) and run (lanes/t3/queue_probe.ts, the real bootstrap app with a
  scripted model through the TUI's own busy path and event handler; run as
  `HOME=<scratch> ./x js --preload ./lanes/t3/sea_stub.ts lanes/t3/queue_probe.ts`, the preload
  stubs `node:sea`, which bun lacks): the input box is emptied; statuses `Queueing input...`,
  `Input queued.` (`Input queued (2 pending).` for a second); a panel ` Queue (1) ` above the
  input box with the hint `Submitted after the next tool call.` and `1.  <text>`; the input
  history keeps it; the box's placeholder while busy is `Type to queue input`. Delivery: NONE in
  the terminal interface. `delivery: "auto"` lands in the turn's pending inputs on the `queue`
  lane, which only the desktop protocol layer promotes (queue-auto-drain.ts); the TUI empties
  the panel at `TurnComplete`/`TurnError`. Measured: 1 model call in the 1.5 s after the turn;
  with a TodoRead call in between, 2 calls and the request after the tool result has no queued
  text; the original's own test says "keeps sendInput(auto) queued until the command layer
  promotes it".
- Built: zc-tui app_queued_inputs.rs whole port (panel content, `upsert_queued_input`,
  `remove_queued_inputs`, `queued_input_panel_height`; the React tree is replaced by a struct the
  host draws), 2 tests. chat_view.rs `Ui::queued`, the panel between the suggestion panel and
  the input box with one margin row (the original's order), rows fit inside the box (content
  width = box width minus 4; the original passes the outer width and lets the box clip).
  chat.rs `queue_input` (statuses), `queue_after_turn` -> `QueueStep`, App: Enter during a turn
  queues, empties the box, keeps the history entry; the busy placeholder from the copy.
- COORDINATOR'S DECISION 2026-12-01 04:30 (snapshot 0f27a5e): this deviation stands as built;
  losing typed text silently, as the original's terminal interface does, is not acceptable on
  this screen. Deviations 2 to 5 accepted.
- DEVIATION (the user's input is never lost): at a turn's end the screen follows the original's
  DESKTOP path instead of dropping the queue: a completed turn starts the oldest queued input as
  the next prompt (user row, memory recall, all as typed), the rest stay queued for the turns
  after it (head promotion, `shouldAutoDrainV4QueueHead`); a stopped (Escape) or failed turn
  holds the queue in the original (turn.ts sets `queueAutoDrain = false`), and the screen then
  puts every queued text back into the input box (one per line, before what is typed) with the
  status `the turn ended early: the queued input is back in the input box`. The queued prompt
  goes before completion notices (they wait for the end of that turn). If the coordinator wants
  the terminal original exactly (drop at the turn's end), `queue_after_turn` is the one place.
- Not ported: the original's `Queueing input...` transient status (the screen queues at once),
  editing or removing a queued item (the desktop has it, the terminal does not).
- Tests: chat.rs `prompts_sent_during_a_turn_are_queued_and_taken_up_after_it` (statuses,
  complete starts the head and keeps the rest, stopped and failed restore `one\ntwo\ndraft`);
  chat_view.rs `queued_prompts_stand_in_the_queue_panel_over_the_input_box` (80x30 painted:
  title, hint, `1.  second prompt`, margin, then the input box; 5 queued: ` Queue (5) `, rows 2
  and 3, `+ 2 more queued`, no `prompt 4`); zc-tui app_queued_inputs 2 (texts and cuts pinned by
  the probe's `copy.*` and `row.*`).
- Not covered by a test: the App's key handler and event loop (they need a terminal); they call
  the tested functions.

Final checks of parts 1 and 2 (2026-12-01): `x mine -p polybius` 0 diagnostics in lane files,
whole build 0 errors 0 warnings; `x clippy-mine` 0 findings in polybius and zc-tui; `x fmt-mine`
applied; tests polybius 120/120 (lib 65, agent_loop 7, approval 22, bash_tool 17 (lane t2's),
file_tools 3, home_file 3, tools 3), zc-tui 30/30, zc-core 160/160; 0 failed, 0 ignored.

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
