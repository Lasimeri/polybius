# Seams of `polybius chat` owned by lane t3 (replaces lanes/t1/API.md sections 4 to 6)

Files: `crates/polybius/src/chat_tools.rs`, `chat_approval.rs`, `chat_session.rs`, `chat_view.rs`,
`chat.rs`; the permission core in `crates/zc-core/src/permission/` and
`tool/executor/permission_*.rs`.

## 1. Registering a tool

- A tool is a `zc_core::tool::types::ToolEntry` (contract, metadata, handler, optional
  `resolve_model_contract`, `validate_input`, `format_model_content`, `runtime_input_schema`).
  Models: `read_tool_entry()`, `write_tool_entry()`, `edit_tool_entry()`.
- `ChatTools::new(session)` offers, in this order of registration: Agent (section 6c), Read,
  Write, Edit,
  `chat_tools_exec::entries()` (lane t2: Bash, Glob, Grep), TodoRead, TodoWrite,
  AskUserQuestion, EnterPlanMode (description of the screen's search switch
  `chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED`), ExitPlanMode, `session.memory.entries()`
  (the five memory tools while the memory is on).
- SendMessage and ReplyToChannel are registered (after Skill; offer order ends `Write,
  SendMessage, ReadSessionContext, ReplyToChannel`). The screen sets neither
  `ToolExecutionContext::subagent_port` nor `topic_resource_port`, so they refuse with the
  original's texts; installing a real port is what would make them deliver.
- Context ports every call gets: file system, read-file state, `session_store`
  (`ChatSession::todos`, a `zc_core::tool::types::ToolSessionStore`), `session_mode_port`
  (`ChatSession::mode_port()`), the execution ports, the working-directory setter. The request lists them in ZCodium's provider-visible order
  (`zc_core::tool::provider_visible_order`): the known names sorted, every other name (the memory
  tools) after them in registration order. `ChatTools::register(entry)` adds or replaces one.
- The definition sent to the model must equal `ref/golden/req-001.json`; pattern:
  `chat_tools::tests::assert_golden_definition("Write")`.

## 2. The call path (`ChatTools::execute`)

Order: registry miss (`Tool not found: <name>`), cancelled (`Tool execution cancelled`), runtime
schema (`<tool_use_error>InputValidationError: ...`), `validate_input`
(`<tool_use_error>message</tool_use_error>`), PERMISSION (section 3), handler, then:
- a handler result that arrives after the cancel token fired: the entry's
  `cancellation.user_visible_message`, error result (the executor's race with the signal);
- a handler output `{ result: false, errorCode, message }`: `<tool_use_error>message</tool_use_error>`
  for the model, `message` on the row (Edit's failures);
- otherwise `format_model_content` (empty: `(<tool> completed with no output)`), `is_error` by
  `isErrorForToolResult` (explicit `isError`/`is_error`, else Bash's provider error or
  `interrupted`), and the row's `result_display` from `create_tool_result_display` (file diffs
  only, as the terminal UI draws them; section 5).

## 3. Permission

```rust
pub struct PermissionAsk {
    pub reason: Option<String>,          // "Tool has side effects and requires approval"
    pub rule_id: String,                 // "mode.build.sideEffect", "safety.bash.<rule>", ...
    pub risk_level: RiskLevel,
    pub side_effect_scope: ToolSideEffectScope,
    pub approval_mode: Option<PermissionApprovalMode>,   // user-once: no "Always allow"
    pub options_policy: Option<PermissionOptionsPolicy>,
}
pub enum ToolPermissionAnswer {
    Allow, Deny { message: String }, Ask(PermissionAsk), Modify { input: Value },
    DenyWithFeedback { message: String, reason_source: PermissionBrokerReasonSource }, // plan review
}
pub trait ToolPermissionGate: Send + Sync { fn decide(&self, request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer; }
pub trait ApprovalPrompter: Send + Sync {
    fn ask(&self, request: &ToolPermissionRequest<'_>, ask: &PermissionAsk, cancel: &CancelToken) -> ToolPermissionAnswer;
}
```

- `ChatTools::new` installs `SessionGate` (`ChatTools::set_gate` replaces it): the ported
  `PermissionService::check_permission` in the session's mode (`ChatSession::mode()`: plan, build,
  edit, guarded, yolo; plan mode on top), over `resolve_runtime_permission_capability(entry,
  runtime)` where `runtime` is lane t2's `resolve_bash_permission_capability` for Bash, and over
  the project's rules (`ChatSession::project_permission`). On top, the user's order: under a
  tool-wide project rule, a Bash command the dangerous-command matcher flags still gets the
  single-use question.
- No prompter: a call that asks is denied (`Permission denied for <tool>`). Tests that need an
  allowing prompter: `AllowAll` in `tests/file_tools.rs`.
- The screen installs `chat_approval::ScreenPrompter::new(tx, turn, session)` per turn. It builds
  the broker request (`chat_approval::broker_request`: reason, rule, risk, scope, the session's
  mode, options policy, and the user's tool-wide rule `tool_wide_permission_updates(tool)`; none
  for a single-use ask) and waits for the screen through `zc_tui::app_permission`. The broker's
  answer is read by `zc_core::tool::executor::permission_response::interpret_permission_response`:
  allow, `Modify { input }` (AskUserQuestion's answers, normalized by the tool's schema; the
  handler runs with it), deny. Answers the model reads: the tool's result, `Denied in TUI`,
  `Permission request cancelled`. "Always allow in this project" adds the rule to
  `ChatSession::project_permission` and, when the screen saves, stores it for the project
  (`ChatSession::store_project_grant`; loaded again by `load_project_rules` at start and on
  every new or reopened session). `/permissions [remove TOOL]`: `chat::permissions_command`.

- Every permission denial goes through `ChatTools::denied_outcome` (createPermissionErrorResult's
  fields, then `zc_core::tool::executor::turn_control::with_plan_exit_denied_turn_stop` and
  `with_workflow_refine_denied_follow_up`). `ToolOutcome { result, patch, turn_control,
  follow_up }`: `chat_agent::turn_loop` ends the turn after a result with
  `stop_turn_after_result` (later calls of the step fail with
  `chat_agent::TOOL_CANCELLED_AFTER_TURN_STOP`) and appends each trimmed follow-up as
  `PartChange::FollowUp` (a real user message after the step's results, drawn as the user's band)
  before the next request.

## 4b. The plan review of ExitPlanMode (the screen's; the original broker's desktop question)

- `ApprovalPrompt::plan_review: Option<zc_tui::app_model::PlanReviewState>`; the ScreenPrompter's
  queue callback sets it for ExitPlanMode (`chat_approval::with_plan_review`).
- `App::draw` calls `chat_approval::fit_plan_review(review, content_width, terminal_rows)`;
  `bottom_panel` draws it; keys go to `chat_approval::plan_review_key` (returns
  `PlanReviewOutcome::{Open, Hint, Answered}`), paste to `plan_review_paste`.
- The answer becomes the broker result through `plan_approval_response_to_broker_result` (allow,
  deny with `plan_approval_feedback`, plain deny).

## 4. Modes and the yolo toggle

- `ChatSession::set_mode(mode)`, `ChatSession::mode()`; the screen: Shift+Tab (plan, build,
  guarded, yolo), `/mode [id]`, `--mode`, `POLYBIUS_MODE`.
- The user's yolo toggle = guarded mode: `ChatSession::set_yolo(None | Some(bool)) -> status text`,
  F5, `/yolo [on|off]`, `--yolo`. Screen labels (`chat_view::screen_mode_label`): guarded is
  `yolo`, the original's yolo is `Unrestricted`.

## 5. The approval panel and other bottom panels

- `chat_view::BottomPanel { title, border: Role, rows: Vec<PanelRow>, status: Option<String> }`,
  `PanelRow { text, role, height }` (rows are word-wrapped to `panel_content_width(cols,
  sidebar)` and given `height` rows; the box adds 4: border and padding). `Ui::panel` set means the
  input box is replaced; `status` is shown on the status row.
- `chat_approval::bottom_panel(prompt, content_width, status)` builds the approval panel from
  `zc_tui::app_approval_panel::approval_panel` (the original's rows), plus the tool-wide scope row
  (`tool_wide_scope_row`), with Bash's whole command in the input row.
- Keys while a prompt is queued: every key goes to `zc_tui::app_approval::handle_approval_key`
  as a `zc_tui::app_selection_keyboard::TuiKeyEvent` (`chat_approval::tui_key`: opentui's key
  names, modifiers, typed text); a prompt with `question_state` (AskUserQuestion) hands it to
  `zc_tui::app_question_state::handle_question_key`, and `chat_approval::bottom_panel` draws it
  as the question panel (`zc_tui::app_question_panel`, fixed height ten).

## 5b. Plan mode, reminders, todos

- `SessionMode { mode, plan_enabled, pre_plan_mode }`: plan mode is a flag on top of the
  permission mode (`set_mode(Plan)` keeps the mode, any other mode clears the flag);
  `ChatSession::tui_mode()` is what the screen shows (`plan` while the flag is on). Turning the
  flag off sets `plan_exit_reminder` (`take_plan_exit_reminder()`).
- `chat_agent::turn_loop` attaches, before each request, the plan mode exit notice, the plan mode
  reminder and the TodoWrite reminder (`zc_core::runtime::helpers::runtime_reminders`) as
  `PartChange::Reminder(ReminderPart { source, body })`: the first step's reminders go in front
  of the prompt (`PartList::lead_messages`), later ones after the tool results
  (`PartList::model_messages`). The rules read `ChatSession::reminder_history()` (earlier turns)
  plus `PartList::reminder_entries()` (this turn).
- Todos: `ChatSession::todos` holds the lists; the screen's list is `Conversation::todos`, set
  from each finished TodoWrite result (`zc_tui::app_events::todos_from_tool_result`), drawn in
  the sidebar by `zc_tui::app_sidebar::todo_lines`.

## 6. The tool row

- A result's diff: `ToolPartPatch.result_display` from `zc_tui::app_tool_diff_display::
  format_file_diff_display` of the `file_diff` payload (`create_tool_result_display`): 12 rows with
  one column of line numbers and diff tones, `... diff truncated`.
- Progress: `tool_call_progress` events through `chat_agent::progress_sink` (`outputPreview.text`,
  else the tails).

## 6b. Completion notices (R14) and the input queue (BRIEF-5)

- Mid-turn: `chat_agent::turn_loop` takes `exec.take_background_task_notices()` before every
  request after the first (not while a cut answer continues): `ReminderPart { source:
  chat_parts::TASK_NOTIFICATION_SOURCE, body }`, in front of the step's other reminders;
  `ReminderPart::history_entry` files it as a `legacy_synthetic` user message.
- Idle: `chat::install_notice_wake(session, tx)` posts `NetEvent::TaskNotice`;
  `chat::begin_idle_notice_turn(chat, session, prefix)` opens the turn (`Item::TaskNotice(body)`,
  model-only, not drawn, then the streaming reply), `chat_agent::run_notice_turn` /
  `spawn_notice_turn` run it (`TurnInput::TaskNotice`: no memory recall, first reminders after
  the notice). `chat::turn_prefix(...)` is the prefix code every turn uses.
- Queue: `Ui::queued` (drawn as the original's queue panel from
  `zc_tui::app_queued_inputs::queued_input_panel`), `chat::queue_input`,
  `chat::queue_after_turn -> QueueStep::{Nothing, Start, Restore}`.
- A saved session (lane t2) must keep `Item::TaskNotice` in its place: `history_messages` sends
  it as the notice message followed by its reply's first reminders.

## 6c. Subagents (BRIEF-6, stage 1: foreground)

- `ChatTools::new` offers Agent first (`create_agent_tool_entry(Some(false))`: no workflow line).
  `ChatTools::set_subagent_port(port)` (every call's `ToolExecutionContext::subagent_port`;
  `provider_visible_tool_names` is the offered list), `set_user_instructions` /
  `user_instructions` (the home file the turn's prefix carries; `chat::launch` sets it from
  `chat::turn_instructions`), `prompter()`, `retain(names)` (a child's tool set).
- `chat_agent::run_turn*` installs `chat_subagent::ScreenSubagentPort::new(SubagentHost {..})`
  when the tools offer Agent; `chat_agent::run_child_turn(spec) -> (TurnEnd, PartList)` runs a
  child on the calling thread (its events go to `spec.tx`, a private mailbox).
- `ChatSession::child(session_id, working_directory)`: own id, history, todos, read state, plan
  flag, command ports; the parent's mode (copied), permission service and project rules
  (shared), memory off. `adopt_child_commands(ports)`: an ended child's command ports, stopped by
  `stop_background_tasks` and `shut_down`. `agent_listing()` / `record_agent_listing(delta)`: the
  announced listing deltas (reset by `reset`); a saved session must keep them.
- `ApprovalPrompter::for_child(session, origin)` (default `None`: share the prompter);
  `ScreenPrompter` answers with a prompter that sends the request under the parent's session
  with the child's `origin` (`with_subagent_origin`); `chat_approval::bottom_panel` adds the row
  `chat_approval::origin_row` (`Agent <type>: <description>`) first (approval panel only, not the
  question panel).
- `NetEvent::Subagent { turn, change: SubagentChange::{Started(SubagentRow), Ended {..}} }`;
  `Conversation::subagents`; the sidebar section `Subagents (n running)`, two rows per running
  child, `Ended (n)` folded (shown once a child has run).
- `chat_view::QUEUE_HINT` replaces the queue panel's hint.
- Stage 2 (BRIEF-8): `ChatSession::background_agents` (`chat_subagent::BackgroundAgents`:
  `running()`, `wait_for_threads(timeout)`, `enter_turn(prompter) -> TurnPrompterGuard`,
  `turn_prompter()`), `ChatSession::agent_output_root` (scratch root in tests),
  `ChatSession::with_exec_options(options)` (the session's and its children's command ports from
  one options maker; use it in tests that run commands in a child). The session's
  `SubagentTaskStop` is registered on its ports at the first background launch.
  `chat_approval::ScreenPrompter::without_handler(session, origin)`: the CLI broker's deny.
- Stage 3 part 1 (BRIEF-9, SendMessage): `ScreenSubagentPort` implements `send_message`.
  `ChatSession::coordinator_inbox` (`chat_subagent::CoordinatorInbox`): open only while a
  child's turn runs; `chat_agent::turn_loop` takes it before every request after the first
  (`ReminderPart` source `chat_parts::INCOMING_MESSAGE_SOURCE`, before notices) and at a text-only
  answer continues the turn while it holds a message (`hold_open_for_pending`). Every ended child
  is kept in `BackgroundAgents` (`EndedChild`: session + conversation) for a resume. A saved
  session would have to keep the child's conversation for a resume across screen runs (lane
  t2's child-session API).
- Stage 3 part 2 (BRIEF-10, RespondToCoordinator): `ChatTools::set_coordinator_response_port`
  (a child's tools: offers RespondToCoordinator, calls run with `runtime_scope` subagent);
  `ChatSession::subagent_messages` (`chat_subagent::SubagentMessages`: `push`, `take_all`,
  `take_first`, `set_wake`); `chat_agent::turn_loop` takes them before every request after the
  first (`ReminderPart` source `chat_parts::SUBAGENT_MESSAGE_SOURCE`, after the coordinator inbox,
  before notices); idle: `chat::begin_idle_subagent_message_turn` ->
  `chat_agent::run_subagent_message_turn` / `spawn_subagent_message_turn`
  (`TurnInput::SubagentMessage`, `Item::SubagentMessage(text)`: model-only, not drawn; a saved
  session must keep it in its place, R21). `chat::install_notice_wake` wakes for both queues.
- Stage 4 part 1 (BRIEF-17, profiles): `ChatSession::with_agent_profiles(storage_root)` (off by
  default: built-ins only; the screen passes `chat_session::default_agent_storage_root()`,
  tests a scratch root), `load_agent_profiles()` (also run by `reset`, i.e. `/new`, `/clear`,
  `/resume`, `/fork`), `agent_definitions()` (what the listing, compaction and the subagent port
  use), `agent_profile_notices()` (one `Agent profile diagnostic: <message>` per file the load
  could not take; `chat::session_command` `/new` and `chat::reopen_session` add them as dim
  notices, the screen's start too). Fields `agent_storage_root`, `agent_profiles` (a child shares
  its parent's). `chat_agent::TurnInput::CoordinatorInput` (a child's turn: first reminders
  after the prompt). zc-core: `subagent::profile::load_zcode_agent_profiles`,
  `runtime::methods::subagent::{resolve_subagent_permission_mode,
  resolve_subagent_execution_state, resolve_subagent_tool_allowlist, FilteredSkillPort}`,
  `runtime::helpers::subagent_selection::resolve_subagent_selection`,
  `subagent::runner::resolve_allowed_tools`.
- Stage 4 part 2 (BRIEF-19, the child view): `SubagentChange::{Prompt, Event}` (no `Eq`),
  `chat_subagent::RELAY_THREAD` (`polybius-subagent-relay <agent id>`, joined when the child's
  turn returns); `Conversation::child_transcripts` (agent id -> `Conversation`),
  `chat_state::show_child_results`; `Ui::child_view: Option<chat_view::ChildView>`,
  `Ui::subagents_ended_open`, `chat_view::{click_target, ClickTarget, subagent_order,
  subagent_status_label, CHILD_TRANSCRIPT, CHILD_HEADER, SIDEBAR}`; `chat::{child_view_key,
  ChildViewKey, open_child_view, apply_click_target, agents_command, AGENTS_LIST_HEADING,
  AGENTS_LIST_HINT}`; `reopen_session` fills `Conversation::subagents` from
  `ScreenStore::child_sessions`. `SubagentRowStatus::Lost`. The screen's tool row turns running
  on the executor's `tool_call_started` (emitted by `ChatTools::execute` after the permission,
  through the call's event emitter), not before `execute`.
- R20 (BRIEF-10 part 2): `ChatTools::offered_metadata()` (the usage rows' tool facts);
  `ToolOutcome::permission: Vec<chat_store::ToolPermissionStep>` (written by the turn loop before
  `tool_settled`); `chat::InputHistory` (`new(store, directory)`, `record(session_id, text,
  kind)`, `older(typed)`, `newer()`, `reset()`) and `chat::records_slash_command(line)`.

## 6d. Checkpoints, `/rewind`, `/fork` (BRIEF-12, R22) and saved subagent responses (R21)

- `chat_agent::turn_loop`: after `tool_settled` of every executed call,
  `recorder.workspace_checkpoint(&execution)` (only a successful Write or Edit makes one; a
  child's goes into the child's session).
- `chat::checkpoint_command(name, argument, chat, session) -> bool` (`/rewind`, `/fork`),
  `chat::checkpoint_list_text(fork, &[CheckpointSummary])`, `chat::parse_rewind_args(args) ->
  RewindRequest::{Status, Fork(target), Message, Apply(target)}`, texts
  `CHECKPOINTS_NEED_SAVE`, `CHECKPOINTS_WAIT_FOR_TURN`, `MESSAGE_REWIND_NOT_PORTED`.
- `Conversation::model_notice(ReminderPart) -> bool`: a model-only notice of a control turn
  joins the newest reply after its last step (as a reopen restores it); not drawn.
- `chat_subagent::SubagentMessages` holds `SubagentResponse { block, ids: SubagentMessageIds }`:
  `push(response)`, `take_all() -> Vec<SubagentResponse>`, `take_first() -> Option<String>` (the
  block; the response is kept for `take_delivered()`, the idle turn's saver). Saved with
  `TurnRecorder::subagent_message` (mid-turn `true`, idle `false`); `Conversation::restore` turns
  a reply's first `subagent_message` reminder into `Item::SubagentMessage` and formats a mid-turn
  one with `SubagentReplySteer`.

## 6d2. Result fields and the reopen hydrator (BRIEF-14)

- `ToolOutcome::fields: chat_store::ToolResultFields` (serialization, display, read_file_state,
  perf), saved by the turn loop with `tool_settled_with`. `ToolExecutionContext::
  record_read_file_state_metadata` (zc-core) is how Read, Write and Edit hand their state over.
- `zc_core::tool::executor::result_serialization::serialize_output(output, entry)` is the model
  text of every successful result. `ChatSession::restore_read_file_state(&LoadedSession)` (called
  by `chat::reopen_session`) runs `zc_core::agent::read_file_state_hydrator::hydrate_read_file_state`.

## 6e. Context compaction, part A (BRIEF-13, R23b)

- `chat_agent::compact(CompactCall { spec, trigger, history, phase, overflow, rows, progress })
  -> CompactOutcome::{Compacted(Box<Compacted>), Failed { reason, notice }, Cancelled { notice }}`:
  the ONE call of the screen's compaction (part B: `chat_compact::compact` with
  `EndpointSummaryModel`). `CompactTrigger::{Auto(Decision), Reactive, Manual { instructions }}`.
  `ChatTools::set_prefix_len` / `prefix_len()`: how many leading request messages are the
  context prefix (the screen sets it per turn; tests default 0). `run_compact_command(spec,
  line, instructions)` / `spawn_compact_command`, events `NetEvent::Compaction(CompactionEvent::
  {Progress, Ended})`; in a turn the entry is `PartChange::Compaction(Box<CompactionEntry>)`.
  `chat::begin_compact_command(line, chat, prefix) -> Option<CompactCommand>`.
  `Conversation::restore(items, compactions, row)`; `ChatSession::compacted(listing)`.
- `ChatSession::compaction()` (`SessionCompaction { policy, last_answer, window_option,
  server_window }`, `window()`), `set_context_window_option`, `set_server_context_window`,
  `context_window()`; `AnswerUsage::at(message_index) -> LastAnswerUsage`.
- Turn loop: `policy.begin_turn()`; before every request `check_context` (decide, rapid refill,
  `compact`); `run_step` keeps the step's usage in `last_answer`; `tool_batch_done()` after each
  tool batch; an overflow -> `take_reactive_attempt()`, `compact(Reactive)`, then
  `MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE` (part B: retry the same request after a compaction).
- `ChatOptions::context_window`; `Conversation::{context_window_option, server_context_window,
  begin_compaction, fail_compaction, retry_compact_command, is_compacting,
  post_compact_tokens}`; `Item::Compaction(Box<chat_parts::CompactionEntry { timeline,
  history, tokens }>)` (a completed one restarts `history_messages`);
  `chat_view::compaction_row`.
- zc-tui `app_compact_timeline`: the original's timeline helpers (see the file).
- R27 (the user's setting): `ChatOptions::auto_compact`, `chat::apply_start_auto_compact`,
  `chat::auto_compact_command`, `ChatSession::{set_auto_compact, auto_compact}`,
  `SessionCompaction::auto_threshold`, `Conversation::{auto_compact, auto_compact_setting,
  auto_compact_threshold, returned_prompt}`, `chat_view::auto_compact_value`,
  `NetEvent::ContextFull { turn, text, first_request }`, `chat_agent::overflow_counts`,
  `CompactTrigger::Auto { tokens, threshold }`.

## 6f. MCP (BRIEF-15, lane t2's R26 over `chat_mcp`)

- `ChatSession::mcp: Option<Arc<McpSession>>`, `mcp_launch: Option<Arc<McpLaunch>>`;
  `start_mcp(home, env) -> Vec<String>` (diagnostic notices), `stop_mcp()` (owner only),
  `mcp_questions()`, `answer_mcp(name, answer)`; `reset` restarts, `shut_down` stops, `child`
  borrows. The screen: `App::new` after the `--resume` reopen.
- Turn: `chat_agent::run_turn_on` -> `offer_mcp_tools` (wait_ready, then register after the
  built-in and memory tools). Subagent: `chat_subagent` registers the parent's entries before
  `retain(child_tool_names(...))`. Rows: `ChatTools::execute` sets `fields.display` /
  `fields.serialization` from `McpSession::result_fields`.
- Screen: `chat::mcp_command(session, args)`, `chat::mcp_question_key(session, key, &mut
  choice)`, `chat_approval::{mcp_question_panel, mcp_question_key, MCP_QUESTION_DEFAULT,
  MCP_QUESTION_HELP}`, `Ui::mcp` (sidebar section `MCP`, polled every 1,000 ms in `tick`).
- BRIEF-16 (yolo asks nothing): `ChatSession::start_unasked_mcp() -> Vec<String>` answers every
  open question "start once" (run memory only, nothing stored) when `tui_mode()` is guarded or
  yolo, else returns nothing; notice `MCP server <name> started from <file> (<screen label>: not
  asked)`. `App::tick` calls it before every draw (catches start, `/new`, reopen, every mode
  switch path). `chat::mode_key(session, key) -> Option<String>` = Shift+Tab and F5 (status to
  flash); `App::key` gives it the key before the MCP question, so the mode keys pass the panel.

## 7. Memory (coordinator's `chat_memory`)

- `ChatSession::with_memory(memory)`; `ChatSession::new` keeps it off (no test can open the user's
  store). The screen: `Memory::start()` unless `--no-memory` or `POLYBIUS_MEMORY=off`.
- `chat_agent::run_turn`: before the first request, `memory.context(prompt, session_id)`; a block
  goes in front of the prompt as a user message `Memory::reminder(&block)` for this turn's requests
  and as `NetEvent::Recalled { turn, block }` (one dim row; `/memory last`); then the prompt is
  recorded; after the turn every thought, call (`<Tool>\n<compact JSON>`), result and answer text.
- `/memory ...` runs `memory.command` on its own thread; the answer comes back as
  `NetEvent::Notice`. Sidebar row `memory`; `memory.flush()` when the screen leaves.
