# Lane t2 requests (files lane t2 does not own)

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
