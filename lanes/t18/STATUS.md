# Lane t18 STATUS (run 19, 2026-12-22): `polybius chat` on the ported runtime, behind a switch

## Run 19

Counts before the first edit: polybius unit 153, agent_loop 106, approval 38, bash_tool 20,
file_tools 3, home_file 3, runtime_loop 34, runtime_screen 61, tools 3; zc-tui 77; 0 failed.
After item 1: the same but `runtime_screen` 65.

### Where the next run resumes

1. `crates/zc-tui/src`: the first file of the table "Item 2" (section Run 18) that is still a
   skeleton, in the order of that section's list; its hints there hold.
2. Then the 24 component skeletons, each with a probe of its own.

### Item 1: slash commands typed while a turn runs

Probe `busy_command_probe.ts` / `.out` (22 rows, 0 machine paths): the original's whole interface
(`TuiApp`) under its own test renderer (`@mbears/opentui-react/test-utils.js`, typed keys and
captured frames), on the real `createTuiSubmitPrompt` and the assembled application with a gated
model. This way of probing needs no hook runtime and suits the components of item 3.

| the original (BUSY, IDLE rows) | this screen before | now, both paths | scenario |
|---|---|---|---|
| `/model`, `/effort` answer at once; the running turn's next request keeps its model and level, the next turn has the new one (`served`) | at once, but see the defect | equal | `commands_typed_while_a_turn_runs_on_both_paths` |
| every other command, known or not (`/mode`, `/compact`, `/help`, `/new`, `/mcp`, `/exit`, `/locale`, `/nope`), is queued with the prompts, in the order typed (`queueLength` 1, 2, 3), and acts on nothing meanwhile; the queue panel lists it | ran at once | equal | the same, and `a_queued_compact_and_exit_run_after_the_turn_on_both_paths` |
| what is queued is dropped at the turn's end: no command runs, no request carries one (`mode` stays build, `exited` false) | - | DELIBERATE DIFFERENCE, the one the prompts have since run 3 (`queue_after_turn`): after a completed turn the queue runs, oldest first; after a stopped or failed one it goes back into the input box | both |
| `/mode edit` and Enter choose plan, `/mode` alone too | plan | nothing changed | `the_mode_a_typed_text_chooses_on_both_paths` |
| the answer of `/model` stands after the running step (text, tool call) and before the next step's text | DEFECT, fixed | equal | `a_line_printed_during_a_turn_leaves_it_running_on_both_paths` |

The defect (older than this run, both paths): `Conversation::notice` pushed its line behind the
streaming reply, and a turn counts as running only while its reply is the last item. After any
such line the input box was free, and the turn's tool calls and text were never shown. Before the
fix the scenario printed for A and for B: "the turn runs on: false", then the rows `Say one.`,
`Working on it.`, `Model switched to local/m2 (enabled).` and nothing else. Now the reply carries
the line with the step it came in (`Reply::notices`), and a running `/compact` stays the last
item too (the line goes before it).

Path B had a second fault of the queue: a `/compact` typed in a turn stood in `ui.queued`, which
the next session event overwrites with the runtime's own queue (read, not reproduced). Commands
now go through the runtime's admission like prompts.

This screen's own commands (`/agents`, `/yolo`, `/memory`, `/permissions`, `/autocompact`, ...) are
queued too, as every command the original does not know. Shift+Tab still switches the mode at once
(run 18's scenario); F5 does too (read, no scenario during a turn).

`tui_helpers_probe.ts` fed malformed model options (18 rows said `/model undefined/undefined` or
held them as input); repaired and recorded again, 442 rows, the other 424 unchanged.

## Run 18

Counts before the first edit: polybius unit 153, agent_loop 106, approval 38, bash_tool 20,
file_tools 3, home_file 3, runtime_loop 34, runtime_screen 57, tools 3; zc-tui 69; zc-bootstrap
23; 0 failed. After item 1: the same but `runtime_screen` 60. After item 2a: zc-tui 72.
At the end: zc-tui 77, `runtime_screen` 61.

### Where the next run resumes

1. `crates/zc-tui/src`, the table "Item 2" below: the sidebar (2b) is done; next the ten rows of
   skeletons with recorded rows, in this order: `app_keyboard_helpers`, `app_submit_resolver`,
   `app_keyboard_suggestions`, `app_copy`, `app_motion`, `app_markdown_theme`, `app_markdown`,
   `app_workflow_seed`, `app_file_mentions`, `app_input_history`, `app_result`. Their originals
   were read in run 18; what a fresh reader needs:
   - `app_result` calls `append_agent_result` (`app_submit.rs`), `create_selection_state`,
     `valid_context_usage` (`app_event_data.rs`), all ported; many setters, best a trait or a
     state struct; with `preserveTurnState` it stops after the messages and the status.
   - `app_workflow_seed`: `TuiWorkflowRunSeed` is in `app_workflow_mirror.rs`; the order is
     replay, then list, then seed, then one notice per resumable run in the server's order; every
     failure is swallowed.
   - `app_file_mentions`: offsets are UTF-16 units; `PromptInputEditor` comes from the skeleton
     `app_input_pane` and needs only cursor offset, logical cursor, delete range, insert, plain
     text and focus: a trait. `app_input_history`: the types are in `types.rs`
     (`TuiRecallPreviousInput`), `to_draft_attachments` in `app_input.rs`.
   - `app_motion`: `Math.round` on colour channels; colours that are no `#rrggbb` switch at the
     threshold 0.35. `app_markdown_theme`: `ThemeTokenStyle` is a library type, to be declared.
2. Then the components (24 skeletons without rows): each needs a probe of its own first
   (`react_probe.ts`; `record`, `texts` and `section_texts` in `app_sidebar.rs` show the test).
3. (closed in run 19: a typed `/mode` in a running turn is queued.)

### Waits of `runtime_screen.rs` (last block of run 18)

`Program::transcript` returns at 200 ms of quiet, which is also true while an answer has not
begun: that was the flake of `a_background_subagent_and_its_notice_on_both_paths` (by reading the
code; not reproduced). New: `Program::answered(command, text)` waits until the settled transcript
changed and holds the text, `Program::compacted` waits out a `/compact`. Every read of the
transcript right after a submit in the file uses them: `agents_screens` (`/agents`), the scenario
of the saved older count (`/compact`, three `/autocompact`), the last `/autocompact` of
`the_window_the_server_reports_on_both_paths`, the loop of the memory commands, and `/rewind`,
`/rewind latest`, `/fork latest` of the rewind scenario. Left: `/mode` and `/model` followed by a
settle and then another submit (the program takes them in order, nothing is read between).

R-T18-18 is in (8af3436): the mode scenario has both Reads in one answer again, and
`the_reads_of_one_answer_stand_in_call_order_on_both_paths` pins the order of six.

### Item 2: `crates/zc-tui/src` (this table replaces run 15's)

93 files: 56 ported, 37 skeletons of one line. The record of run 17,
`tui_helpers_probe.ts` / `.out`, has 442 rows for 18 files, each with its input, read by the tests
of the files below. Its paths are invented (`/home/someone/...`).

| file | state | rows of the record |
|---|---|---|
| `types.rs` | COMPLETE (run 18): options, callbacks, workspace paths, workflow summaries, `TuiSelectionInput`, `TuiSelectionPending` | - |
| `app_model.rs` | COMPLETE (run 18): `ActiveSelectionInput`, `ActiveSelectionPending`, `SubmitValueOptions`, `McpSidebarState`, `SidebarState` | - |
| `app_selection_keyboard.rs`, `app_selection_panel.rs`, `app_selection_state.rs` | COMPLETE (run 18): text field and pending rows. `handle_selection_key` hands on the submit options and takes the cancel callback; its caller `chat.rs` (`resume_menu_key`) follows | selectionKeys 10, selectionItems 1 |
| `app_sidebar_layout.rs` | COMPLETE (run 18): `SidebarController` and its functions | sidebarLayout 20, sidebarController 2, sidebarConstants 1 |
| `app_sidebar.rs` | COMPLETE (run 18); the subagents block is not in the recorded rows (its section has its own test) | sidebar 8 |
| `app_sidebar_mcp.rs`, `app_sidebar_modified_files.rs`, `app_sidebar_api.rs` | COMPLETE (run 18) | mcpSection 6, modifiedFilesSection 4, apiSection 4 |
| `app_keyboard_helpers.rs` | skeleton | complete 40, historyNavigation 4, modeSwitchKey 3, expansion 28, ctrlc 6 |
| `app_submit_resolver.rs` | skeleton | submitted 48 |
| `app_keyboard_suggestions.rs` | skeleton | suggestion 84 |
| `app_copy.rs` | skeleton | copy 20 |
| `app_motion.rs` | skeleton | shimmer 35, shimmerText 3, spinner 7 |
| `app_markdown.rs`, `app_markdown_theme.rs` | skeletons | markdownText 32, markdownMode 2, markdownRules 1 |
| `app_workflow_seed.rs` | skeleton | seeding 11, seedFunctions 1 |
| `app_file_mentions.rs` | skeleton | activeMention 16, cursorOffset 1, mentionWindow 7, mentionController 7 |
| `app_input_history.rs`, `app_result.rs` | skeletons | inputHistory 14, applyResult 16 |
| the other 24 skeletons | components and what they need | none yet |

### Item 1: the permission modes and a switch in a running turn

Probe `mode_permission_probe.ts` (23 lines): the assembled application, a scripted model, an MCP
server of its own. Rows: MODE (7), SWITCH (10), SCREEN (2), INPUT, KEY (3).

| the original | path A | path B | scenario |
|---|---|---|---|
| build: a Write, a changing Bash command and an MCP call ask; `echo` and every Read (outside the project too) do not. edit: the Write does not ask. guarded, yolo: nothing asks. plan: Write and changing Bash refused, the MCP call asks; plan over yolo: it does not. auto: everything refused | equal | equal | `every_mode_asks_for_the_tools_the_original_asks_for_on_both_paths` (auto is not on offer on the screen: not compared) |
| a switch while a tool runs: every call that starts later, and the turn's next request, follows the new mode; the running call goes on | equal | equal | `a_mode_switch_while_a_tool_runs_on_both_paths` (3 switches) |
| Shift+Tab while a question waits: the panel takes the key, nothing switches | equal | equal | `the_mode_key_while_a_question_waits_on_both_paths` |
| `app.setMode` while a question waits (SWITCH build-*, plan-*; no key of the interface reaches it): the question stays, its answer holds, the calls after it follow the new mode | not reachable | not reachable | recorded only |
| the question shows the prepared input (the schema's key order) | was the model's order, FIXED (`ChatTools::run_call`: check, question and handler use `prepareInitialToolExecutionInput`'s result) | equal | the same scenario |

Differences seen, not changed:
- A call the mode refuses stays `pending` in the original and on B, `failed` with its reason on A
  (run 14's difference for a denied call; SCREEN rows).
- The original and B schedule the Reads of one answer before the calls that stand ahead of them
  (SCREEN plan-six-in-one: rows 5, 6, 1, 2, 3, 4); A keeps the model's order.
- NEW, path B, 2 of 10 runs: the rows of two Reads of one answer stand in either order. Cause:
  `streaming_tool_coordinator.rs` starts one free thread per call, so the scheduled events race.
  Request R-T18-18 (the file is lane t23's); the scenario sends one Read per answer.
- (Probed and closed in run 19, item 1, with the next point.) A typed `/mode` during a turn: this screen runs every slash command at once, on both paths; the
  original's `sendInput` does that for `/model` and `/effort` only and queues the rest (read, not
  probed).
- `/mode edit` and Enter choose plan, whose description holds "edit" (the original's filter: read,
  not probed); edit mode comes from `--mode edit`.

Probe trap: the project remembers its last mode, and plan keeps the mode below it; the probe sets
build first.

## Run 17

Counts before the first edit: unit 153; agent_loop 106, approval 38, bash_tool 20, file_tools 3,
home_file 3, tools 3; `runtime_loop` 34; `runtime_screen` 53; zc-tui 69; zc-bootstrap library 21;
0 failed. After item 1: the same but `runtime_screen` 54; after items 2 and 3: 57.

### Where the next run resumes

1. Item 4: `crates/zc-tui/src` (run 16's list below, points 1 and 2).

### Item 1: the context source of the original, on both paths

The original (`context_source_request_probe.ts`, 6 rows) asks its context source once, at the
session's first turn: a file changed after the start and before the first prompt counts, one
changed later does not; a new session asks again. The shell named is the one the Bash tool runs
(`initializeSessionShellEnvironment` before the resume and the context), with or without `SHELL`.

| what | before | now |
|---|---|---|
| environment facts, date | `chat_session::env_info`, `current_date` (own code) | `chat_session::context_sources`: `NodeContextSourceAdapter`, asked with the runtime's request |
| instruction files | `chat::instruction_files`, read at the program's start | the same snapshot; read again before the first turn (`ChatSession::ensure_context`) and after `/new` |
| path B | `ScreenContextSource` with path A's facts | the adapter `create_app.rs` makes by default; no change to that file was needed |
| the shell on path B | never settled; named `sh` without `SHELL` | settled in the user execution boundary, as create-app.ts |

Scenario `the_context_source_of_the_original_feeds_the_first_request_on_both_paths`: 5 cases, 7
requests per path; the environment block and the whole context message equal the record. Both
paths were wrong in LATE and NOSHELL before, by reading (the old code was not run against it).

Not a stand-in, an addition of this program: the home file (`~/CLAUDE.md`), put before the files
the adapter finds (`chat::with_home_file`; `HomeFileContextSource` on path B).

### Items 2 and 3: done

- 2a `mcp_call_meta_probe.ts`, extended: a second response with two calls. 3 calls, 1 trace, 1
  turn, 3 spans, 2 parents: the parent is the model REQUEST's span, shared by the calls of one
  response. Path A named the turn's span; now `ChatTools::begin_request` opens a span at every
  request (`chat_agent::run_step`). Scenario `the_parent_spans_of_mcp_calls_on_both_paths`. The
  record holds no machine path (SCRATCH) and no raw id.
- 2b `provider_output_limit_probe.ts`: m1 4,096, after the switch m2 2,048, back 4,096. Both paths
  already sent that; checked in `a_model_command_after_a_turn_on_both_paths`.
- The refused queued prompt: `a_refused_queued_prompt_is_not_saved_on_both_paths`; both paths
  were right already.
- 3 `endpoint_model_line_probe.ts`: the original writes `<provider id>/<model>`. Registered under
  `polybius`, as the screen registers its plain endpoint, it writes `polybius/m`: equal. CLOSED.
  An endpoint added without a name gets the id `new-provider` from the original's own service.
  THIS PROGRAM'S CHOICE (coordinator's ruling): `--base-url` is this program's addition, and its
  provider id stays `polybius`.

### Found with item 2: the permission mode never reached path B's runtime

`--mode`, `--yolo`, `/mode`, F5 and Shift+Tab changed the screen only; the runtime stayed in the
configuration's mode (`build`), so a Write or an MCP call asked in yolo, and the screen did not
show `Plan` after EnterPlanMode. Fixed: the runtime is built with the session's mode
(`ChatRuntimeExtras::mode`), a switch goes through `runtime.setExecutionState` as the original's
`app.setMode` does, a tool's switch comes back (`App::sync_runtime_mode`). Scenario
`a_mode_switch_reaches_the_tools_on_both_paths`. The original's rule (`permission/service.ts`:
yolo and guarded allow without a question) is read, not probed; path A uses its port. Not yet
compared on path B: a mode switch while a turn runs and a question waits.

Probe trap: the original imports the user file into the personal provider file once, with that
run's port. A probe that reuses its directory must set the port there, or it waits on a dead one.

## Run 16

Items 1 to 4 and 6 done; item 5 (the terminal interface files) not started, on the coordinator's
order (context). Switch unchanged (off by default).

Counts before the first edit: unit 153; agent_loop 106, approval 38, bash_tool 20, file_tools 3,
home_file 3, tools 3; `runtime_loop` 33; `runtime_screen` 50; zc-tui 69; zc-bootstrap library 21;
0 failed. At the end: the same but `runtime_loop` 34 and `runtime_screen` 53; 0 failed.

`the_memory_commands_on_both_paths` failed in 2 of 15 runs of a first batch (once each path's
snapshot was short of `stored at`): it took its snapshot after 200 ms of quiet, before the store
had answered. It now waits for each command's answer; the batch was repeated in full.

### Where the next run resumes

1. `crates/zc-tui/src`: first the partly ported files to their full originals: `types.rs` (the
   rest: `TuiOptions`, `TuiSelectionInput`, `TuiSelectionPending`, the callback types),
   `app_model.rs`, `app_sidebar_layout.rs` (the controller), `app_sidebar.rs`. No existing name or
   meaning changes.
2. Then the 40 one-line skeletons: those without components (`app_keyboard_helpers`,
   `app_input_history`, `app_submit_resolver`, `app_result`, `app_copy`, `app_markdown`,
   `app_markdown_theme`, `app_motion`, `app_workflow_seed`, `app_file_mentions`,
   `app_keyboard_suggestions`, `app_sidebar_api`), then the components. The table and the way a
   component is carried are in run 15's section "Item 4".
3. Next stand-in to remove: the screen's environment facts and instruction files, by the ported
   context source adapter (`crates/zc-adapters/src/context/index.rs`, complete since 3affabe).
4. The one open difference: the model line of the screen's plain endpoint (below).

### What was done

| item | probe | Rust test or scenario | result |
|---|---|---|---|
| 1 observation | `subagent_observation_probe.ts`, recorded again: `modelStreaming: "on"` as the terminal interface submits, the stream's `start` event, a read once the child asked | `runtime_loop`: `the_subagent_observation_equals_the_originals_record` | 10 of 10 lines equal; no change to the port |
| 1 sidebar while a child runs | - | `a_background_subagent_and_its_notice_on_both_paths` (read before `server.release`) | equal |
| 2 the count after `/compact` | `compact_count_probe.ts`, 6 path lengths | `the_window_the_server_reports_on_both_paths` (allowance out; also the system message of all 5 requests, summary requests included) ; `a_session_saved_with_the_older_count_continues_on_both_paths` | path A was wrong, fixed |
| 3a output limit after `/model` | `model_window_limit_probe.ts` | `the_output_limit_follows_the_models_window_on_both_paths` | path B was wrong, fixed: 32,000 / 7,695 / 32,000 |
| 3b a refused prompt | `refused_prompt_probe.ts` HOOK, CREATION | `a_refused_prompt_is_not_saved_on_both_paths`; agent_loop `the_guard_hands_the_prompt_back_and_compact_still_works` | path A was wrong, fixed |
| 4 what an MCP call tells | `mcp_call_meta_probe.ts` | `mcp_calls_on_a_stdio_server_on_both_paths`, `a_tool_call_on_a_remote_mcp_server_on_both_paths` | path A was wrong, fixed; both equal the record but the ids |

Causes:
- 2: the original keeps the system prompt as three system messages and rounds each up in the
  estimate; the adapter merges them on the wire. Path A merged them before counting. No message is
  longer on B: run 15's guess was wrong. Now `chat_session::prefix_messages` keeps them apart and
  `chat_agent::merge_leading_system_messages` merges them in the turn and summary requests.
  Sessions saved before: the store never held a system message; an older count in a compaction's
  row is not shown when a session is reopened (`none measured yet`, as before).
- 3a: the runtime's registry gave every model of the endpoint the first model's window. Each model
  now has its own (`ChatRuntimeExtras::model_windows`; of a configured provider also its own output
  maximum, read, not probed). Path A sends no output limit, as before.
- 3b: the original stores nothing of a prompt a hook refuses, and the user message alone of a
  prompt whose model cannot be created (it stays in the history). The guard refuses by rule and
  hands the prompt back, so HOOK is its counterpart. Path A stored the prompt and a failed answer;
  now it holds these writes until the context check (`Saver::hold`, `release`, `refuse`), the
  memory row, the reminder history and the agent listing with them.
- 4: path A sent an empty `trace_id` and no `span_id`, `parent_span_id`, `turn_id`. Every call of
  path A now has a trace, a child of the turn's (`ChatTools::name_turn`).

What the original tells an MCP server with a tool call (recorded raw in
`mcp_call_meta_probe.out`): the tool's name and arguments, and `_meta` with `trace_id`, `span_id`,
`parent_span_id`, `session_id`, `turn_id`, `runtime_scope` "main", `workspace_path`,
`workspace_key` (the full path too), `client_mode` and `delivery_kind` "desktop-continuous", the
same ten again under `com.zcode/request-context`, and `progressToken`. A stdio and an http server
get the same fields; the http headers carry none of them. OWNER'S DECISION: whether a remote
server may get the workspace path and the session ids at all.

### Path B compared with path A, as measured (run 16)

Equal: run 15's "Equal", and NEW the count after `/compact`, the sidebar's subagent section while
a child runs, what a refused prompt leaves in the store, what an MCP call tells its server.

Different by the original's behaviour: run 14's list, unchanged (path B's output limit now
follows the model).

Different and open (0 since run 17): the model line for the screen's plain endpoint is closed.

Not yet audited (1, run 17): a mode switch while a turn runs and a question waits, on path B.

Stand-ins: run 15's table; one row struck in run 17.

### Probes and files (run 16)

All with `HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`; each writes
its `.out` beside it. NEW: `compact_count_probe`, `model_window_limit_probe`,
`refused_prompt_probe`, `mcp_call_meta_probe`; changed: `subagent_observation_probe`.
`crates/polybius/src/{chat.rs, chat_agent.rs, chat_compact.rs, chat_runtime.rs, chat_session.rs,
chat_tools.rs}`; `crates/polybius/tests/{agent_loop.rs, approval.rs, runtime_loop.rs,
runtime_screen.rs}`.

## Run 15

Wound down early on the coordinator's order (context two thirds full). Done: the path-length fix
of `runtime_screen.rs` (committed c159c24), item 1, the theme package of item 4. NOT started:
items 2, 3, and the rest of item 4. Switch unchanged (off by default).

Counts before the first edit: unit 153; agent_loop 106, approval 38, bash_tool 20, file_tools 3,
home_file 3, tools 3; `runtime_loop` 33; `runtime_screen` 49; zc-tui 59; 0 failed.
At the end: the same polybius counts but `runtime_screen` 50 (1 new, the id mask's own test);
zc-tui 69 (10 new); zc-bootstrap library 21; 0 failed; test homes
`target/t18/test-home/20261222-041934-2024725` (polybius) and `20261222-042030-2038083` (zc-tui)
0 entries each; `./x mine` "whole build: 0 errors and 0 warnings in all files"; strict clippy of
polybius, zc-tui and zc-bootstrap exit 0; fmt-mine exit 0; ten repeated runs of
`runtime_screen`: 10 of 10 passed (50 each).

### Where run 16 resumes

1. Item 1, the one gap: no Rust test compares `subagent_observation.rs` itself with
   `subagent_observation_probe.out` (the original's real application object: foreground after its
   turn; background while the child waits and after it ended; transcripts; a stranger's id). It
   is shown through the program only (the two subagent scenarios, both after the child's end).
   Suggested place: `crates/polybius/tests/runtime_loop.rs`, `ChatRuntime::subagent_observation()`,
   one JSON line per state with ids and times masked as the probe masks them. The sidebar WHILE a
   child runs is not compared on both paths either (a scenario could call `subagent_section`
   before `server.release`).
2. Item 2, first: the count after `/compact` (below, "Different and open", 1 token). When it is
   fixed the allowance of 1 token in `the_window_the_server_reports_on_both_paths` comes out
   (helper `last_count`).
3. Item 2 (a) and (b), item 3 as in the brief: nothing probed yet.
4. Item 4, next files: `types.rs` (the rest: `TuiOptions`, `TuiSelectionInput`,
   `TuiSelectionPending`, the callback types), `app_model.rs`, `app_sidebar_layout.rs`,
   `app_sidebar.rs` to their full originals (all are in the list; the coordinator's terms: no
   existing name or meaning changes), then the files without components, then the components.
5. Item 5: this list, rewritten from scenarios after items 2 and 3.

### What was done

| item | state | probe / scenario | result |
|---|---|---|---|
| Path length (coordinator) | done, c159c24 | `RUNTIME_SCREEN_PATH_PAD` = 0, 1, 2, 3, 12, 25, 41: 50 of 50 each | Both paths of a scenario run in the same directory `<scenario>/run`, renamed to `a` / `b` after the run; random ids are zeroed across a row wrap (`zeroed_ids`); `the_memory_commands_on_both_paths` runs three lengths every time |
| 1 subagents on path B | done, one test missing (resume 1) | `subagent_query_probe.ts` 58 cases, `subagent_view_probe.ts` 20 lines (26 hook steps in one of them), `subagent_observation_probe.ts` 10 lines; `a_foreground_subagent_and_its_view_on_both_paths`, `a_background_subagent_and_its_notice_on_both_paths` | Path B's section, `/agents` and view come from the ported chain and equal path A's; path A's rows are pinned as literals |

How path B is wired: `ChatRuntime` has a second sink (`SessionEventForwarder`, every session event
as `NetEvent::RuntimeSessionEvent`) and `subagent_observation()`; `App::start_subagents` builds
`zc_tui::app_subagents::Subagents` over it after each runtime build; each read runs on a registry
thread and comes back as `NetEvent::SubagentRead`; `App::sync_subagents` turns the ported view
values into `Ui::runtime_subagents` before each frame; `chat_view.rs` draws them. The idle loop
polls every 33 ms while a transcript loads (200 ms before).

Files of item 1 (each a full port, tests from the probe):

| Rust file | TypeScript lines | state | probe cases |
|---|---|---|---|
| `crates/zc-bootstrap/src/zcode_protocol/subagent_session_query.rs` | 494 | done | 35 projections, 9 pages |
| `crates/zc-bootstrap/src/session_transcript.rs` | 216 | done | 14 |
| `crates/zc-bootstrap/src/app/subagent_observation.rs` | 131 | done; own test missing | 10 lines recorded, not replayed |
| `crates/zc-tui/src/app_subagents.rs` | 210 | done | 26 steps |
| `crates/zc-tui/src/app_subagent_transcript.rs` | 135 | done | 5 |
| `crates/zc-tui/src/app_subagent_view.rs` | 97 | done | 5 |
| `crates/zc-tui/src/app_sidebar_subagents.rs` | 147 | done | 8 |
| `crates/zc-tui/src/app_subagent_events.rs` | 37 | was a full port already (compared line by line) | - |

### Item 4: the skeletons of `crates/zc-tui/src`

10 of the 50 are done; the other 40 are untouched one-line skeletons.

| file | TypeScript lines | state | probe cases |
|---|---|---|---|
| `theme/types.rs` | 76 | done | through defaults |
| `theme/defaults.rs` | 126 | done | 2 (every token of both themes) |
| `theme/legacy_palette.rs` | 51 | done; the proxy is `palette()` and the key enum `PaletteColor` | 1 (+ 2 above) |
| `theme/state.rs` | 30 | done | 12 combinations |
| `theme/terminal.rs` | 71 | done | 11 |
| `app_sidebar_section_header.rs` | 46 | done | 2 |
| `app_subagents.rs`, `app_subagent_transcript.rs`, `app_subagent_view.rs`, `app_sidebar_subagents.rs` | 589 | done | see above |
| `theme/index.rs` (not a skeleton of the 50) | 19 | done | the barrel |
| `types.rs` (not of the 50) | 355 | partial: this run added the subagent reader types; missing `TuiOptions`, `TuiSelectionInput`, `TuiSelectionPending`, the other callbacks | - |

How a component is carried: a view value (rows with a `PaletteColor`, what a click does), React
state and hooks as a state struct or parameters, asynchronous calls as closures the owner spawns
and settles. `lanes/t18/react_probe.ts` runs the original's components and hooks as functions
under a small hook runtime (`Host`), expands the element tree and reads the text rows: use it for
the remaining components.

### Path B compared with path A, as measured (run 15)

Equal: everything in run 14's "Equal" list below, but the count after `/compact`; NEW the
subagent section of the sidebar, `/agents` and the subagent view (the two subagent scenarios).

Different by the original's behaviour: run 14's list, unchanged. By the port's own order, from
its probe cases and not from a scenario: path B lists ended subagents newest first (`Load more`
after 20), path A oldest first.

Different and open (4):
- NEW, a correction of run 14: the count after `/compact` differs by at most 1 token, by the
  length of the working directory's path (`the_window_the_server_reports_on_both_paths`; 2,790 on
  A and 2,791 on B at pad 41, 3 of 3 runs; equal, 2,777, at pad 0, 3 of 3). Known: all five
  requests have equal message lengths on both paths; the estimate is per message
  ceil(characters / 3) (`compact/manual.rs estimate_message_tokens`); A's sum is that of the wire
  messages (6,618 / 3 = 2,206, + 102 + 149 + 333). B's is one more, so one message is counted 1 or
  2 characters longer there; the system message is the one whose length the pad changes. Not
  probed, a guess: the runtime holds the system prompt as blocks and joins them for the estimate
  with two line breaks where the wire text has one.
- The model line for the screen's plain endpoint (run 14).
- Read, not probed: the output limit after `/model` to a model with another window (run 14).
- Read, not probed: a prompt the guard refuses, saved as a failed turn on A only (run 14).

Different and drawn by the stand-in screen, seen while wiring: the original's section is a scroll
box with a height limit and coloured item backgrounds, and it is shown (`No subagents yet.`) also
without a subagent; the screen draws all rows, no backgrounds, and leaves an empty section out.
On path B a reopened session lists its subagents through path A's `saved_subagents` until the
first prompt builds the runtime. With saving off there is no store, so path B lists none.

Not yet audited: empty.

### Stand-ins of path B (run 14's table, with what changed)

- STRUCK: the subagent part of "the transcript, sidebar and input box": replaced by
  `app_subagents.rs`, `app_subagent_transcript.rs`, `app_subagent_view.rs`,
  `app_sidebar_subagents.rs`, `subagent_observation.rs` (`chat_view.rs` still paints the rows).
- STRUCK: `/agents` of the command list, for a running runtime (`App::runtime_agents_command` is
  this program's own keyboard route over the ported controller; the original has none).
- STRUCK (run 17): environment facts and instruction files.
- All other rows of run 14's table below are unchanged.

### Probes (run 15)

`subagent_query_probe.ts`, `subagent_view_probe.ts`, `subagent_observation_probe.ts` with
`HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`; `theme_probe.ts`
without the preload. Each writes its own `.out` beside it, which the Rust tests include.

### Files (run 15)

`crates/zc-bootstrap/src/{session_transcript.rs, app/subagent_observation.rs,
zcode_protocol/subagent_session_query.rs}`; `crates/zc-tui/src/{types.rs,
app_sidebar_section_header.rs, app_sidebar_subagents.rs, app_subagent_transcript.rs,
app_subagent_view.rs, app_subagents.rs, theme/{types,defaults,state,legacy_palette,terminal,
index}.rs}`; `crates/polybius/src/{chat.rs, chat_client.rs, chat_runtime.rs,
chat_runtime_events.rs, chat_state.rs, chat_view.rs}`; `crates/polybius/tests/runtime_screen.rs`;
`lanes/t18/{STATUS.md, react_probe.ts, subagent_query_probe.ts, subagent_query_probe.out,
subagent_view_probe.ts, subagent_view_probe.out, subagent_observation_probe.ts,
subagent_observation_probe.out, theme_probe.ts, theme_probe.out}`.

## Run 14

Switch unchanged (off by default). Counts before the first edit: unit 153; agent_loop 106,
approval 38, bash_tool 20, file_tools 3, home_file 3, tools 3; `runtime_loop` 33;
`runtime_screen` 36; 0 failed. At the end: the same, `runtime_screen` 49 (13 new, 3 rewritten);
0 failed; `runtime_screen` 10 of 10 runs passed (49 each); test home
`target/t18/test-home/20261222-033134-1815857` 0 entries; `./x mine` "whole build: 0 errors and 0
warnings in all files"; `./x clippy -p polybius --all-targets -- -D warnings` exit 0 (two earlier
tries stopped at 3 `type_complexity` errors in lane t23's `crates/zc-cli`); fmt-mine exit 0.

The owner's order of 03:13 ("Port everything, don't reuse code", as the coordinator applies it):
a gap in path B is closed by porting the original, never with path A's loop code; what is not a
port is marked "not ported: stand-in" below.

| item | state | probe / scenario | cause and result |
|---|---|---|---|
| 1a ExitPlanMode declined with feedback | the original's behaviour, path B unchanged | `plan_feedback_probe.ts` FEEDBACK, PLAIN, WRITE; `exit_plan_mode_declined_with_feedback_on_both_paths`, `a_denied_write_on_both_paths` | The original's runtime emits `permission_resolved` (`deny`) and no `tool_call_result` or `tool_call_error`; its reducer leaves the row `pending` and draws no feedback row. NEW: the same holds for EVERY call the user denies, a Write included |
| 1b guard at a full context | done | `full_context_probe.ts` FULL-OFF, FULL-DEFAULT; `the_guard_at_a_full_context_on_both_paths`, `the_guard_in_the_middle_of_a_turn_on_both_paths` | The original has no guard (2 requests). Path B runs the screen's guard before it hands the prompt over (`App::runtime_context_is_full`): same count, text, 1 request, prompt back in the input box |
| 1b, found with it | done | `full_context_probe.ts` SEAM-BELOW, SEAM-ABOVE, OFF-ABOVE; `an_automatic_compaction_that_runs_on_both_paths`, `the_window_the_server_reports_on_both_paths` | `/autocompact` and `--auto-compact` never reached path B, nor did the window the server reports (it assumed 128,000), nor the count after a compaction. Now through the original's own `compact` configuration (`enabled`, `contextWindow` = threshold + output reserve, `bufferTokens` 0: silent at 149,990, compacts at 150,000), the model's window, and `compact_boundary` |
| 1c missing answer row | done | `automatic_compaction_at_the_threshold_on_both_paths` | The separator was pushed as an item behind the streaming reply; the reply was no longer the last item and every later event of the turn was dropped, so every automatically compacted turn lost its answer. Now the entry is a part of the reply at its place among the reducer's messages |
| 2c subagents | audited, one difference open | `a_foreground_subagent_and_its_view_on_both_paths`, `a_background_subagent_and_its_notice_on_both_paths` | Rows, requests, the child's request and the notice equal; the view is not (below). Fixed: B wrote the child's output to `<HOME>/.polybius/cli/subagents`; now `<storage>/cli/agents` (create-app.ts line 273), and its storage root follows `storage.dir` / `ZCODE_STORAGE_DIR` |
| 2d MCP stdio | done | `mcp_calls_on_a_stdio_server_on_both_paths` | Panel, result and `Tool execution timed out after 1500ms` equal; 0 server processes left |
| 2h memory | done | `the_memory_commands_on_both_paths`, `the_five_memory_tools_on_both_paths` | Equal, digits masked |
| 2f a compaction that runs | done | `an_automatic_compaction_that_runs_on_both_paths` | 5 requests each, all equal after the system message; the fifth carries the summary |
| 3 remote MCP | done | `a_tool_call_on_a_remote_mcp_server_on_both_paths`, `a_remote_mcp_server_with_an_authorization_on_both_paths`, `escape_ends_the_wait_for_an_authorization_on_both_paths`, `an_mcp_session_authorizes_a_remote_server_with_its_opener` | `McpSession::start_with` (opener, credential store); the address in the transcript, also during a turn; turns do not wait for an authorization; Escape disconnects the waiting server only; leaving the program does not wait |
| 4 list | done | below | |

### Path B compared with path A, as measured (run 14)

Equal (each by its scenario in `runtime_screen.rs`):
- Everything in the "Equal" lists of run 12 and run 13 below (scenarios unchanged and passing).
- NEW The answer after a compaction check; an automatic compaction that runs, its summary, the context in use after it (`automatic_compaction_at_the_threshold_on_both_paths`, `an_automatic_compaction_that_runs_on_both_paths`).
- NEW `/autocompact`, `--auto-compact`, the window the server reports, the count after `/compact` (2,776 on both) (`the_window_the_server_reports_on_both_paths`).
- NEW The guard before a prompt (`the_guard_at_a_full_context_on_both_paths`). An addition of this program (README), not ported: stand-in; the original has none.
- NEW A foreground and a background subagent: rows, requests, notice (the two subagent scenarios).
- NEW An MCP call on a stdio server, its panel, its timeout (`mcp_calls_on_a_stdio_server_on_both_paths`).
- NEW An MCP call on a remote server, without and with an authorization; Escape (the three remote scenarios).
- NEW The `/memory` commands and the five memory tools (the two memory scenarios).

Different by the original's behaviour:
- No key: A sends no `authorization`, B `Bearer none` (`the_first_request_of_a_session_on_both_paths`; `provider_keyless_probe.ts`).
- B sends `max_completion_tokens=32000`, A no output limit (`the_first_request_of_a_session_on_both_paths`; `main_request_limit_probe.ts`).
- NEW A call the user denies stays `pending` on B, without a reason line; A shows `failed` and `Denied in TUI` (`a_denied_write_on_both_paths`; `plan_feedback_probe.ts` WRITE).
- ExitPlanMode declined with feedback: B `pending`, no result row, no feedback row (`exit_plan_mode_declined_with_feedback_on_both_paths`; `plan_feedback_probe.ts` FEEDBACK).
- NEW A context that fills up in the MIDDLE of a turn with automatic compaction off: A ends the turn with the guard's text, B sends the request (`the_guard_in_the_middle_of_a_turn_on_both_paths`; `full_context_probe.ts` FULL-OFF). The README's sentence on the guard is true of B for prompts only.

Different and open:
- The subagent sidebar and view: `/agents` says `No subagents yet.` on B (`a_foreground_subagent_and_its_view_on_both_paths`, `a_background_subagent_and_its_notice_on_both_paths`). Not ported (one-line skeletons outside this lane's list): tui/src/app-subagents.ts, app-subagent-transcript.ts, app-subagent-view.tsx, app-sidebar-subagents.tsx; bootstrap/src/app/subagent-observation.ts, session-facade.ts.
- The model line for the screen's plain endpoint (`polybius/m` on both): no measured counterpart in the original (`model_line_probe.ts` PERSONAL-FILE failed with `Model creation failed`).
- Read, not probed: after `/model` to a model with another window, B's runtime keeps the window it was built with for its output limit (the compaction threshold does follow).
- Read, not probed: a prompt the guard refuses is saved as a failed turn on A and not saved on B.

Not yet audited: empty.

Where path B relies on code that is not a port (from reading path B's imports, not probed):
- The guard before a prompt (`chat.rs`, `chat_compact::CompactPolicy`). not ported: stand-in for nothing (the original has none).
- The transcript, sidebar and input box (`chat_state.rs`, `chat_view.rs`; `RuntimeView::project` maps the ported reducer's state onto them). not ported: stand-in for tui/src/app-transcript-components.tsx, app-sidebar.tsx and the other views.
- Building the runtime (`chat_runtime.rs` `build_chat_runtime_with`, `chat.rs` `ensure_runtime`). not ported: stand-in for bootstrap/src/app/create-app.ts (partly ported), cli/src/tui-prompt-handler-runtime.ts, tui-prompt-handler.ts.
- The provider registry of one endpoint (`screen_registry`). not ported: stand-in for bootstrap/src/app/process-provider-registry-runtime.ts.
- STRUCK (run 17): environment facts and instruction files: the ported `NodeContextSourceAdapter` on both paths.
- Turns the runtime starts by itself (`OwnTurnSink`, `App::runtime_own_turn`). not ported: stand-in for `useSessionEventSubscription` of tui/src/app-session-event-handler.ts.
- Prompts typed during a turn are kept for the next one (`held_after_turn` -> `chat::queue_after_turn`). not ported: stand-in for tui/src/app-submit.ts; a stated difference (README).
- The grants and the approval panel (`ScreenBroker`: `ChatSession::project_tool_grants`, `chat_approval`). not ported: stand-in for the broker of cli/src/tui-prompt-handler.ts and core/src/tool/executor/permission-rules-persistence.ts (ruling R-T18-6).
- MCP start, trust question, `/mcp`, sidebar lines (`chat_mcp.rs`; the client is the ported adapter). not ported: stand-in for the MCP part of create-app.ts, cli/src/command-center/handlers/mcp.ts, tui/src/app-sidebar-mcp.tsx.
- The commands `/model`, `/mode`, `/effort`, `/locale`, `/rewind`, `/fork`, `/resume`, `/agents`. not ported: stand-in for cli/src/command-center/handlers/*.ts and the session commands of the original.
- The memory (`chat_memory.rs`, XKS-Memory). not ported: stand-in for the original's project memory (core/src/memory), by decision; the ported one is off unless configured.

### Decisions the items did not settle (run 14)

1. OPEN for the owner: an MCP call's `_meta` carries session id, turn id and the workspace path, now also to REMOTE servers (printed by `a_tool_call_on_a_remote_mcp_server_on_both_paths`). `chat_mcp.rs` decision O7 said this must be decided again before remote servers. Both paths send it today; whether the original sends the same to a remote server was not probed.
2. A turn does not wait for an authorization; the tools come with a later turn. The original's CLI, bootstrap and terminal packages name no authorization opener (a search of their source), so there was nothing to port.
3. The mid-turn guard was not added to path B (the coordinator's order: the guard stands in front of the runtime).

### Probes (run 14)

Both with `HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`:
`plan_feedback_probe.ts` (FEEDBACK, PLAIN, WRITE), `full_context_probe.ts` (FULL-OFF,
FULL-DEFAULT, SEAM-BELOW, SEAM-ABOVE, OFF-ABOVE).

### Files (run 14)

`crates/polybius/src/chat.rs`, `chat_runtime.rs`, `chat_runtime_events.rs`, `chat_state.rs`,
`chat_mcp.rs`; `crates/polybius/tests/runtime_screen.rs`; `lanes/t18/plan_feedback_probe.ts`,
`lanes/t18/full_context_probe.ts`, `lanes/t18/STATUS.md`.

## Run 13

Switch unchanged (off by default). Counts before the first edit: unit 153; agent_loop 106,
approval 38, bash_tool 20, file_tools 3, home_file 3, tools 3; `runtime_loop` 33;
`runtime_screen` 27; 0 failed. At the end: unit 153; agent_loop 106, approval 38, bash_tool
20, file_tools 3, home_file 3, tools 3; `runtime_loop` 33; `runtime_screen` 36 (9 new, 1
rewritten); 0 failed; `runtime_screen` 10 of 10 runs passed (36 each); test home
`target/t18/test-home/20261222-025253-1700903` 0 entries; `./x mine` "whole build: 0 errors and
0 warnings in all files"; `./x clippy -p polybius --all-targets -- -D warnings` exit 0;
clippy-mine "THE RUN FAILED (cargo exit 101, 2 error lines in all files)" in three tries (its
output names no file; the polybius clippy above, which covers every file of this run, is
clean); fmt-mine exit 0. A unit test changed with item 2: `chat_tools` ReplyToChannel with an
unknown part type now gives the original's `invalid_value` at `parts.0.type` (its recorded
deviation is gone for that input; the text part without text keeps it).

| item | state | scenario / probe | result |
|---|---|---|---|
| clippy `type_complexity` (coordinator) | done | `ZC_LANE=t18 ./x clippy -p polybius --all-targets -- -D warnings` exit 0 | `type Messages = Vec<(String, String)>;` for `later_messages` |
| 2 TodoWrite outside its schema | done | `todo_schema_probe.ts`; `todo_write_with_input_outside_its_schema_on_both_paths` | Original (case SCENARIO): `<tool_use_error>InputValidationError: TodoWrite failed due to the following issue:\nAn unexpected parameter `activeForm` was provided</tool_use_error>`; case MISSING-ONLY: the zod JSON issue list; case EXTRA-ONLY: success. Path A now takes the JSON-schema check's content (`prepare_initial_tool_execution_input` + `validate_initial_model_tool_input`) when its schema check fails, as the original; both paths now give the original's text, asserted byte equal |
| 3 background command without timing | done | `a_background_command_on_both_paths` | The command waits for a file `go` the scenario writes after the turn; the notice starts a turn by itself (third request), the scenario waits for its answer. This exposed a gap of path B: a turn the runtime starts by itself had no subscriber, its rows never showed (measured: 30 s timeout on B, third request sent). Fixed: `OwnTurnSink` subscribed with `subscribeEvents` at the build forwards events while no screen call runs (`NetEvent::RuntimeOwnTurn`); the screen opens a notice turn on `turn_started`, ends it on `turn_complete` / `turn_error`, and the broker holds the panel for it. Rows equal masked, second and third requests equal masked |
| 1 audit | partly | below | a, b, e, g, i done; f measured with differences; c, d, h not audited |
| 4 list | done | below | |

### Path B compared with path A, as measured (run 13)

Equal (each by its scenario in `runtime_screen.rs`):
- Everything in run 12's "Equal" list (scenarios unchanged and passing).
- NEW A stored grant ("Always allow in this project") and the stored mode (Shift+Tab: `Build` to `YOLO ON: ...`) across a restart: the mode comes back, the second Write runs without the panel, rows equal, 4 requests each (`a_stored_grant_and_the_stored_mode_across_a_restart_on_both_paths`).
- NEW `/rewind`, `/rewind latest` (the created file removed), `/fork latest` (a second session), then `--resume ID` of the first session: file and session counts equal, rows equal, the resumed request's messages equal once the rewind and checkpoint ids are masked (`rewind_fork_and_resume_by_id_on_both_paths`). Needed wiring: path B's runtime had no artifact store, so it took no checkpoint (measured: `No workspace checkpoints are available yet.` on B); now `ChatRuntimeExtras::artifact_root` gives it `create_node_tool_artifact_store` rooted at the screen store's artifact root.
- NEW AskUserQuestion: the question panel, Enter, the review panel, Enter; rows and the second request equal (`ask_user_question_and_its_panel_on_both_paths`).
- NEW ExitPlanMode approved in the plan review: rows and the last request equal (`exit_plan_mode_approved_on_both_paths`).
- NEW The generated title: one title request each after a prompt of 38 characters, its messages equal, "Screen title" in the `/resume` list on both (`the_generated_title_on_both_paths`).
- NEW A background command still running at the exit is stopped with the program: 2 processes of the command while running, 0 left after the exit, on both (`a_background_command_is_stopped_when_the_program_exits_on_both_paths`).
- NEW The TodoWrite error text for input outside its schema: the original's on both (see item 2).
- NEW A completion notice that arrives after the turn starts a turn by itself on both, rows and requests equal masked (`a_background_command_on_both_paths`).

Different by the original's behaviour:
- No key: A sends no `authorization`, B `Bearer none` (`the_first_request_of_a_session_on_both_paths`; `provider_keyless_probe.ts`).
- B sends `max_completion_tokens=32000`, A no output limit (`the_first_request_of_a_session_on_both_paths`; `main_request_limit_probe.ts`).

Different and open:
- ExitPlanMode declined with feedback: requests equal (tool result `The plan was not approved by the user.`, then the feedback as a user message), rows not: A row 8 `Tool ExitPlanMode failed`, row 10 the result text, row 13 the feedback row, row 16 the answer; B row 8 `Tool ExitPlanMode pending` and the answer at row 11, no result or feedback row (`exit_plan_mode_declined_with_feedback_on_both_paths`). The original's screen for this case is not probed.
- The guard at a full context (window 10,000 by `--context-window`, `--auto-compact off`, 9,500 prompt tokens): A refuses the second prompt (`Context is full (9,509 of 10,000 tokens). Automatic compaction is off. ...`, 1 request, the prompt back in the input box); B has no such guard: its runtime draws `Context is up to date; no compression needed` and sends the prompt (2 requests) (`the_guard_at_a_full_context_on_both_paths`). The guard and the `/autocompact` setting are the screen's own (README); what the original does at this window is not probed. Wiring added: `--context-window` now reaches B's runtime (`extras.context_window`) when no configured provider gives one (before: B used 128,000).
- Automatic compaction at the threshold (window 10,000, `--auto-compact 75`, 9,000 prompt tokens, one earlier turn): neither path compacts (both draw `Context is up to date; no compression needed`), both send the second prompt with equal messages; A shows the answer (row 14), B shows no answer row (`automatic_compaction_at_the_threshold_on_both_paths`). A compaction that actually runs at the threshold needs more history than this scenario has: not measured.
- The model line for the screen's plain endpoint (`polybius/m` on both): no measured counterpart in the original (`model_line_probe.ts` case PERSONAL-FILE failed with `Model creation failed`).

Not yet audited (no whole-program scenario on path B): a foreground subagent, a background subagent with its completion notice, the subagent view (item c); an MCP tool call on a stand-in stdio server, its approval panel and its timeout (item d); the `/memory` commands and the five memory tools (item h); automatic compaction that runs at the threshold (item f, see above).

### Probes (run 13)

`todo_schema_probe.ts` (`HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/todo_schema_probe.ts`): cases SCENARIO, MISSING-ONLY, EXTRA-ONLY as in item 2.

### Files (run 13)

`crates/polybius/src/chat_runtime.rs` (`OwnTurnSink`, `Driven`, `forward_own_turns`, `open_own_turn`, `close_own_turn`, `ChatRuntimeExtras::artifact_root` and the artifact store), `crates/polybius/src/chat.rs` (`runtime_own_turn`, `own_turn`, the artifact root and the context window for B), `crates/polybius/src/chat_client.rs` (`NetEvent::RuntimeOwnTurn`), `crates/polybius/src/chat_state.rs` (the new variant), `crates/polybius/src/chat_tools.rs` (the JSON-schema content first), `crates/polybius/tests/runtime_screen.rs` (`Messages`, the background scenario rewritten, 10 new scenarios, helpers `choose`, `box_border`, `processes_with`, `title_bodies`, `session_ids`, `a_panel_call`, `answer_at`), `lanes/t18/todo_schema_probe.ts`, `lanes/t18/STATUS.md`.

## Run 12

Switch unchanged (off by default). Counts before the first edit: unit 153; agent_loop 106,
approval 38, bash_tool 20, file_tools 3, home_file 3, tools 3; `runtime_loop` 33;
`runtime_screen` 19; 0 failed. At the end: unit 153; agent_loop 106, approval 38, bash_tool 20,
file_tools 3, home_file 3, tools 3; `runtime_loop` 33; `runtime_screen` 27 (8 new); 0 failed;
`runtime_screen` 10 of 10 runs passed (27 each); test home 0 entries in each of the 13 newest
runs; whole workspace 4,237 passed, 0 failed, 2 ignored (the shared tree holds lane t22's
uncommitted tests too); `./x mine` "whole build: 0 errors and 0 warnings in all files";
clippy-mine "(no clippy findings in lane t18's files)"; fmt-mine exit 0.

| item | state | scenario / probe | result |
|---|---|---|---|
| 1 environment facts | done | `env_facts_probe.ts` (`.out`); `the_environment_facts_of_a_git_repository_and_of_a_plain_directory_on_both_paths` | `ChatSession::env_info` takes the original's git snapshot (`zc_adapters::context::git_snapshot::resolve_git_snapshot`); both paths read it (A through its prefix, B through the screen's context source), so one change serves both. Git repository: `- Is a git repository: yes` and the system message ends with `gitStatus: ...` / `Current branch: main` / `Main branch (...): main` / `Git user: Probe User` / `Status:` `?? b.txt` / `Recent commits:` `af67225 first commit`, byte equal to the probe on A and B. Plain directory: `no`, no section, on A and B. Before: both wrote `yes` or `no` from a `.git` lookup and never the section (read from the old code; the scenario was not run against the old binary) |
| 2 footer's speed | done | `the_footers_speed_after_a_known_pause_on_both_paths` | One clock: the time the program received each piece of the stream (wall ms). Path A stamps its stream's receipt; path B already uses `SessionEvent::timestamp`, which the runtime takes when its adapter receives the piece (run 10), not the frame time. No code change. Server pauses 1,000 ms between the first piece and the usage piece (50 completion tokens): A 48.5 / 48.6 / 48.6, B 47.9 / 47.9 / 47.9 tok/s in three runs (`--nocapture`). Tolerance asserted: each within 10 % of 50.0, the two within 10 % of each other |
| 3 audit | partly | below | 6 new feature scenarios (TodoWrite, TodoWrite outside its schema, WebFetch, Skill, EnterPlanMode, background command); the rest not yet audited |
| 4 list | done | below | |

### Path B compared with path A, as measured (run 12)

Equal (each by its scenario in `runtime_screen.rs`):
- Prompt and answer rows (`a_prompt_and_its_answer_on_both_paths`).
- A Read call and its answer; 0 project memory extraction requests (`a_read_call_and_the_answer_on_both_paths`).
- A Write that asks, Allow once (`a_write_that_asks_allowed_once_on_both_paths`).
- Escape while answering (`escape_while_the_model_answers_on_both_paths`).
- A prompt typed during a turn (`a_prompt_typed_while_the_model_answers_on_both_paths`).
- `/model local/m2` (`a_model_command_after_a_turn_on_both_paths`).
- `/compact` then a turn (`compact_then_a_turn_on_both_paths`).
- Quit and `-c` (`continue_after_a_restart_on_both_paths`).
- The first request: 19 tools in the same order, the 4 messages (`the_first_request_of_a_session_on_both_paths`).
- `Bearer k-test` with a key (`the_key_header_on_both_paths`).
- Bash without and with a question (`bash_calls_and_their_questions_on_both_paths`).
- Instruction files, `--no-home-file`, `--system` (`instruction_files_on_both_paths`).
- `/system TEXT` after the first turn (`a_system_command_after_the_runtime_is_built_reaches_the_next_request_on_both_paths`).
- The data root and its variables (`the_data_root_is_this_programs_own_on_both_paths`, `this_programs_variable_names_win_on_both_paths`).
- The project's names and agent profiles (`a_projects_names_are_read_polybius_first_and_written_polybius_only_on_both_paths`).
- The memory's recall across sessions; the older memory store (`the_memory_recalls_an_earlier_session_on_both_paths`, `an_older_memory_store_gives_one_notice_and_keeps_its_bytes_on_both_paths`).
- NEW The environment facts, git repository and plain directory, equal to the original's (`the_environment_facts_of_a_git_repository_and_of_a_plain_directory_on_both_paths`; `env_facts_probe.ts`).
- NEW The footer's speed: same place (`the_footer_after_an_answer_on_both_paths`) and same value within 10 % after a known pause (`the_footers_speed_after_a_known_pause_on_both_paths`).
- NEW TodoWrite and the todo section: rows (`in_progress: Write the plan`) and the tool result JSON (`todo_write_and_the_todo_section_on_both_paths`).
- NEW WebFetch of a page on 127.0.0.1: the approval panel, then the refusal `WebFetch cannot access private or local IP addresses`, 0 connections to the page server; the original refuses the same (`web_fetch_of_a_loopback_page_on_both_paths`; `webfetch_loopback_probe.ts`).
- NEW The Skill tool loading a project `.polybius/skills/greet/SKILL.md`: listed in the first request, body in the second, the second request's messages after the system message equal (`the_skill_tool_loads_a_skill_md_on_both_paths`).
- NEW EnterPlanMode: rows and the second request's messages after the system message (`enter_plan_mode_on_both_paths`).
- NEW A background command (Bash `run_in_background`): rows and the second request, which carries the completion notice (task-notification, status completed, exit code 0) on both, equal once the random command id, session id and output directory are masked (`a_background_command_on_both_paths`).

Different by the original's behaviour:
- No key: A sends no `authorization`, B `Bearer none` (`the_first_request_of_a_session_on_both_paths`; `provider_keyless_probe.ts`).
- B sends `max_completion_tokens=32000`, A no output limit (`the_first_request_of_a_session_on_both_paths`; `main_request_limit_probe.ts`).

Different and open:
- TodoWrite input outside its schema: rows equal, the tool result's error text differs (A the schema library's JSON issue list about the missing `priority`; B `TodoWrite failed due to the following issue:` / ``An unexpected parameter `activeForm` was provided``). The original's text is not probed yet (`todo_write_with_input_outside_its_schema_on_both_paths`).
- The model line for the screen's plain endpoint (`polybius/m` on both) has no measured counterpart in the original (`model_line_probe.ts` case PERSONAL-FILE failed with `Model creation failed`).

Not yet audited (no whole-program scenario on path B): an MCP tool call on a stand-in stdio server (approval panel, timeout); a foreground subagent, a background subagent with its completion notice, the subagent view; AskUserQuestion and its panel; ExitPlanMode with the plan review; the stop of a background command when the program exits; `/rewind` and `/fork` with checkpoints; `--resume ID`; a stored grant and the stored mode across a restart; automatic compaction at the threshold and the guard at a full context; the generated title; the `/memory` commands and the five memory tools.

### Probes (run 12)

`env_facts_probe.ts` (`HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`; `GIT_CEILING_DIRECTORIES` = the scratch directory, which lies in the port's own repository): output in `env_facts_probe.out`. `webfetch_loopback_probe.ts` (`./x js`): `http://127.0.0.1:8080/page refused: WebFetch cannot access private or local IP addresses`, `http://localhost:8080/page refused: WebFetch cannot access private or local hostnames`, `http://[::1]/page refused: ... IP addresses`, `https://example.com/page allowed`.

### Files (run 12)

`crates/polybius/src/chat_session.rs` (`env_info`: the git snapshot), `crates/polybius/tests/runtime_screen.rs` (8 scenarios, helpers `git`, `git_project`, `environment_block`, `generation_speed`, `tool_results`, `one_tool_call`, `page_server`, `later_messages`), `lanes/t18/env_facts_probe.ts` and `.out`, `lanes/t18/webfetch_loopback_probe.ts`, `lanes/t18/STATUS.md`.

## Run 11

Switch unchanged (off by default). Counts before the first edit: not taken (the first baseline
run was refused by the guard for its redirection and the second started after the first edit;
run 10's end state was 153 unit, 106 + 38 + 20 + 3 + 3 + 3 integration, `runtime_loop` 33,
`runtime_screen` 13, test home 7 entries in 2 of 3 runs). At the end: unit 153; agent_loop 106,
approval 38, bash_tool 20, file_tools 3, home_file 3, tools 3; `runtime_loop` 33;
`runtime_screen` 19 (16 before this run, 3 new, 3 changed); 0 failed; `runtime_screen` 10 of 10 runs passed; test
home after `ZC_LANE=t18 ./x test -p polybius`: 0 entries (two full runs).

| item | state | scenario / probe | result |
|---|---|---|---|
| 1 agent profiles on B | done | `a_projects_names_are_read_polybius_first_and_written_polybius_only_on_both_paths` (now checks the profiles on both paths) | B's runtime takes `ChatSession::agent_profiles` through `ResolveAppRuntimeConfigInput::subagent_profiles` and `built_in_subagent_model_selection_overrides` (the seam create-app.ts uses: `subagentProfiles` from `loadZCodeAgentProfiles`); `.polybius/agents/rev.md` replaces `.zcode/agents/rev.md` and `.zcode/agents/other.md` stays, on A and B |
| 2 R-ROOT-4 tool texts | done | zc-core `the_texts_and_metadata_are_the_originals`, zc-contracts `input_json_schema_is_the_reference`, polybius `the_agent_definition_is_the_golden_one`, agent_loop `without_configuration_the_screen_starts_as_before` (3 body pins, +29 bytes each) | Agent: "(`.polybius/agents/*.md` (or `.zcode/agents/*.md`) frontmatter)"; Workflow `name`: "(built-in or from .polybius/workflows/ or .zcode/workflows/)"; both from `zc_shared::project_dir_name!` / `original_project_dir_name!`. A stated difference from the original's text (headers of agent.rs and workflow.rs) |
| 3 model line | done | `model_line_probe.ts` case CONFIGURED; `the_first_request_of_a_session_on_both_paths`, `a_model_command_after_a_turn_on_both_paths` | original, user file provider `local`: `- You are powered by the model named local/m.` Now: configured provider both paths `local/m1`, then `local/m2` after `/model`; plain endpoint both `polybius/m` (was B `personal:polybius/m`) |
| 4 `/system` after the build | done | `a_system_command_after_the_runtime_is_built_reaches_the_next_request_on_both_paths` (failed first on B: system message still the default body) | `ChatRuntime::set_system_prompt` sets the runtime's `systemPrompt` and rebuilds its context prefix; both second requests start with the custom prompt |
| 5 last test writing into HOME | done | full `./x test -p polybius` | `ScreenInputs::session_root` (`None`: screen; `Some`: `ChatSession::new_with_exec_options` with `exec`, `tmp`, `agents` under it); every test `ScreenInputs` gives `work.with_file_name("session-root")`; test home 0 entries |
| 6 memory, whole program | done | `the_memory_recalls_an_earlier_session_on_both_paths`, `an_older_memory_store_gives_one_notice_and_keeps_its_bytes_on_both_paths` | session 2's request: the element in message 2, role user, on A and B; the recall row on both; the older store: 1 notice row on each path, 1024 bytes unchanged, rows equal |
| 7 list | done | below | |

Item 3 detail. The probe's second case (a provider written into the personal provider file as
`personal:polybius`) failed in the original with `Model creation failed` (the file form the
probe wrote is not one the standalone registry accepted), so what the original writes for the
screen's plain endpoint is not measured: the original has no plain-endpoint mode; the screen's
endpoint is now named by its own provider id `polybius` on both paths, by the rule the CONFIGURED
case shows (the configured provider's own id). Path B registers the screen's endpoint under
`ChatRuntimeExtras::provider_id` (the endpoint's provider id: `local` for a configured provider,
else `polybius`; was always `personal:polybius`); a configured provider of the same id is left
out of the registry and its model ids are listed on the endpoint, so `/model local/m2` binds
`m2` on it. Path A's prefix names `session.selection()`'s provider (`PrefixInput::provider_id`).

Item 4 note: the original has no command that changes a running session's custom system prompt
(read, not probed); `set_system_prompt` is the screen's own seam over the runtime's config.

### Path B compared with path A, as measured (run 11)

Equal (each by its scenario in `runtime_screen.rs`):
- Prompt and answer rows (`a_prompt_and_its_answer_on_both_paths`).
- A Read call and its answer; 0 project memory extraction requests (`a_read_call_and_the_answer_on_both_paths`).
- A Write that asks, Allow once (`a_write_that_asks_allowed_once_on_both_paths`).
- Escape while answering (`escape_while_the_model_answers_on_both_paths`).
- A prompt typed during a turn (`a_prompt_typed_while_the_model_answers_on_both_paths`).
- `/model local/m2`: rows, model `m2`, history carried, model lines `local/m1` then `local/m2` (`a_model_command_after_a_turn_on_both_paths`).
- `/compact` then a turn (`compact_then_a_turn_on_both_paths`).
- Quit and `-c` (`continue_after_a_restart_on_both_paths`).
- The first request: 19 tools in the same order, the 4 messages including the model line `polybius/m` (`the_first_request_of_a_session_on_both_paths`).
- `Bearer k-test` with a key (`the_key_header_on_both_paths`).
- `echo hi` without a question, `rm -f x.txt` with one (`bash_calls_and_their_questions_on_both_paths`).
- Instruction files, `--no-home-file`, `--system` (`instruction_files_on_both_paths`).
- `/system TEXT` after the first turn reaches the next request (`a_system_command_after_the_runtime_is_built_reaches_the_next_request_on_both_paths`).
- The footer's speed in the same place (`the_footer_after_an_answer_on_both_paths`, numbers written `N`).
- The data root `~/.polybius` and its variables (`the_data_root_is_this_programs_own_on_both_paths`, `this_programs_variable_names_win_on_both_paths`).
- The project's names, profiles replaced on both paths (`a_projects_names_are_read_polybius_first_and_written_polybius_only_on_both_paths`).
- The memory's recall across sessions: element in message 2 (user), recall row (`the_memory_recalls_an_earlier_session_on_both_paths`).
- The older memory store: one notice row, bytes kept (`an_older_memory_store_gives_one_notice_and_keeps_its_bytes_on_both_paths`).

Different by the original's behaviour:
- No key: A sends no `authorization`, B `Bearer none` (`the_first_request_of_a_session_on_both_paths`; `provider_keyless_probe.ts`).
- B sends `max_completion_tokens=32000`, A no output limit (`the_first_request_of_a_session_on_both_paths`; `main_request_limit_probe.ts`).

Different and open:
- The footer's speed values (B's from the runtime's event times, A's from the stream's receipt times; `the_footer_after_an_answer_on_both_paths` compares the rows with numbers masked).
- The environment facts on B are the screen's, not the original's git snapshot (waits on the port of the original's context source git part).
- The model line for the screen's plain endpoint (`polybius/m` on both) has no measured counterpart in the original (`model_line_probe.ts` case PERSONAL-FILE failed with `Model creation failed`).

Stated differences from the original's text (R-ROOT-4): the Agent and Workflow tool descriptions
name `.polybius/` first (item 2).

### Probes (run 11)

`model_line_probe.ts` (HOME under `lanes/t18/scratch/home`; `./x js --preload ./lanes/t3/sea_stub.ts`):
`CONFIGURED DEFAULT SELECTION {"providerId":"local","modelId":"m"}`, `CONFIGURED MODEL LINES ["- You are powered by the model named local/m."]`;
`PERSONAL-FILE app failed Error: Model creation failed`, no lines.

### Files (run 11)

`crates/polybius/src/chat_runtime.rs` (`agent_profiles`, `provider_id`, `provider()`,
`selection_on`, `set_system_prompt`, `RUNTIME_PROVIDER_ID` = `polybius`),
`crates/polybius/src/chat.rs` (`ScreenInputs::session_root`, `/system`, `turn_prefix`, extras),
`crates/polybius/src/chat_session.rs` (`PrefixInput::provider_id`), `crates/polybius/src/chat_tools.rs`
(golden Agent text with R-ROOT-4), `crates/zc-core/src/tool/handlers/agent.rs`,
`crates/zc-contracts/src/tools/workflow.rs`, `crates/polybius/tests/runtime_screen.rs`
(4 scenarios, 3 changed), `crates/polybius/tests/agent_loop.rs` (`session_root`, 3 pins),
`crates/polybius/tests/approval.rs` (`provider_id: None`), `lanes/t18/model_line_probe.ts`.

## Run 10

Switch unchanged (off by default). Existing tests before the first edit: 152 unit; 106 + 38 +
20 + 3 + 3 + 3 integration; `runtime_loop` 32; `runtime_screen` 8; all passed. At the end: the
same counts and 0 failed, plus `runtime_loop` 33 (1 new) and `runtime_screen` 13 (5 new);
zc-core 899 passed. Scenario changed to assert what is measured: `a_model_command_after_a_turn_on_both_paths`
(rows now equal) and `a_read_call_and_the_answer_on_both_paths` (0 extraction requests asserted).
Lane t20's edits broke the build twice (zc-adapters, `?` in a non-Result fn; `locale_compare`
private); both built again within minutes.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 what the program sends | done | `the_first_request_of_a_session_on_both_paths`, `the_key_header_on_both_paths`, `bash_calls_and_their_questions_on_both_paths` | - | same 19 tools in the same order (Glob, Grep included); same 4 messages but the model line; B adds `max_completion_tokens`; no key: A no header, B `Bearer none`; key: both `Bearer k-test`; `echo hi` no question, `rm -f x.txt` one question on both |
| 2 project memory | done | `the_originals_project_memory_is_off_on_path_b_unless_turned_on` (function), `a_read_call_and_the_answer_on_both_paths` (program) | `project_memory_switch_probe.ts`: unset 1 extraction request; `memory.enabled` false 0; `memory.use` false 0 | 0 requests on both, no files under the scratch HOME's `memories` |
| 3 instruction files | done | `instruction_files_on_both_paths` (3 variants) | `agents_md_probe.ts` | equal on both paths (text below) |
| 4 footer speed | done | `the_footer_after_an_answer_on_both_paths` | - | both rows `... prompt ~N new in N s gen N tok/s N polybius` |
| 5 `/model` | done | `a_model_command_after_a_turn_on_both_paths` (changed) | - | B rebinds `local/m2`, no notice, rows equal |
| 6 older test files | done (one test left, below) | full `./x test -p polybius` | - | test HOME: 0 entries (was 28) |
| 7 list | done | below | | |

Correction of run 9's list ("What path B still does not do (run 9)"): measured in the real
program in run 10, Glob and Grep ARE offered on path B (same 19 tools in the same order as A);
B does NOT ask for `echo hi` (both run it without a question; both ask once for `rm -f x.txt`);
"the header without a key" IS true (A none, B `Bearer none`: the original's form, R-T18-3).

### 1. What the real program sends

Recorded by `runtime_screen.rs`'s server (now also the `authorization` header). First request,
no key: tools A = B = `Agent, AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Glob,
Grep, Read, Skill, TaskOutput, TaskStop, TodoRead, TodoWrite, WebFetch, Write, SendMessage,
ReadSessionContext, ReplyToChannel`. Messages A = B: `system: You are ZCode, an interactive
coding agent`, `user: <system-reminder>` (context), `user: <system-reminder>` (agent listing),
`user: Say hello.`; texts equal except one line of the system message: A `You are powered by
the model named polybius/m.`, B `... named personal:polybius/m.` (B's provider id). Top-level
keys: A `messages, model, stream, stream_options, tool_choice, tools`; B the same plus
`max_completion_tokens` (run 9 item 4). Before run 10's item 3 change the system message also
differed in the environment section (B `Is a git repository: no`, `Platform: unknown`, `Shell:
unknown`, `OS Version: unknown`, no `gitStatus` block; A `yes`, `linux`, `sh`, the OS, the
`gitStatus` block): B now gets the screen's environment facts through its context source.

### 2. The original's project memory

The original's switches (`bootstrap/src/app/runtime-config.ts`, port `runtime_config.rs` line
342): runtime `memory.enabled` = requested or `features.memory`; `memory.use` = requested or
`memory.use`; `memory.extractionEnabled` (requested only). Probe: with neither set 1 extraction
request after a turn with a Read call; with `memory.enabled` false 0; with `memory.use` false 0.
Path B now sets `memory.enabled` false unless `ChatRuntimeExtras::project_memory`, which the
screen sets when a file or variable layer states `features.memory` true (not the default) and
`memory.use` is not false (`project_memory_explicitly_on`). What each key does:
- `features.memory`: path A: false turns XKS-Memory off (with a notice). Path B: false turns
  XKS-Memory off as on A; true stated explicitly also turns the original's project memory on.
- `memory.use`: path A: false turns XKS-Memory off. Path B: false turns XKS-Memory off and keeps
  the original's project memory off.
- default (neither stated): A XKS-Memory on; B XKS-Memory on, the original's project memory off.

### 3. Instruction files

Scratch HOME with `CLAUDE.md` (`MARKER-HOME-FILE`), `<data root>/AGENTS.md`
(`MARKER-ZCODIUM-AGENTS`), a git project with `AGENTS.md` (`MARKER-PROJECT-AGENTS`). Measured
before the change: A all three in message 1 (the context reminder); B none. The original (probe):
message [4], the context reminder: `<system-reminder>\nAs you answer the user's questions, you
can use the following context:\n# agentsMd\nCodebase and user instructions are shown below. ...
\n\nContents of <home>/.zcodium/AGENTS.md (user default instructions):\n\nMARKER-ZCODIUM-AGENTS
...\n\nContents of <project>/AGENTS.md (workspace instructions):\n\nMARKER-PROJECT-AGENTS...\n\n#
currentDate\n...`; the original reads no `~/CLAUDE.md`. Change: `ScreenContextSource` (chat_runtime.rs),
the runtime's `ContextSourcePort`, answers the config-only snapshot plus the screen's environment
facts (`ChatSession::env_info`) and the instruction files of `chat::turn_instructions` (the
screen's home file first unless `--no-home-file` / `--system`); `--system` goes to the runtime's
`systemPrompt`. Now, both paths, message 1: `# agentsMd` block with the home file, then
`.zcodium/AGENTS.md` (user default instructions), then the project `AGENTS.md` (workspace
instructions), before `# currentDate`; the whole request equal but the model line. `--no-home-file`:
both send the two AGENTS.md files only. `--system "Custom body."`: both system messages end
`\nCustom body.` and are equal, both send the two AGENTS.md files. Waits: the git snapshot part
of the original's context source (lane t20 porting it); the facts are the screen's own, which
path A sends. `/system` typed later does not reach a built runtime (it is read at the build).

### 4. Footer

Cause: path B stamped the reply's times at the screen's receipt; the runtime's events of a
one-piece reply arrive in one burst and were applied in the same millisecond, so the span was 0
and no `total_ms` was set (path A sets it at the usage piece). Change (chat_runtime_events.rs
`stamp`): times come from the events' own `timestamp` counted from the turn's start, and
`model_complete` sets `total_ms`. Measured (one-piece reply): A `gen 272.7 tok/s`, B
`gen 214.3 tok/s`; the scenario compares the rows with numbers written `N` and spaces collapsed
(a value's width moves the padding).

### 5. `/model`

Cause: a configured provider's `/model local/m2` left the screen's model as `m2`;
`ChatRuntime::set_model("m2")` looks in the screen's own provider (`personal:polybius`), which
does not list it, so the runtime was rebuilt with the notice. Change (chat.rs `ensure_runtime`):
for a configured provider the runtime binds `PROVIDER/MODEL` (`local/m2`), registered under its
own id since run 7; a runtime bound to either name is not rebuilt; the rebind shows no notice
(the old "runtime: the session now runs on model" notice is gone). A model neither provider
lists still rebuilds with `rebuilt_runtime_notice`. Scenario f: rows equal; both second
requests name `m2` and carry `Say one.`.

### 6. Older test files

`scratch_session` in agent_loop.rs, approval.rs, bash_tool.rs, file_tools.rs, tools.rs
(`ChatSession::new_with_exec_options` with output, temp and cwd capture under
`CARGO_TARGET_TMPDIR/session-roots-<file>-<pid>`); every `ChatSession::new(` call (20, 24, 3, 1,
3) replaced; home_file.rs had none. Test HOME after `./x test -p polybius`: 28 entries before,
7 after the helpers, 0 at the end of the run (the 7 came from one test, see below; the last full
run left 0). Left: `configured_start::a_refused_child_has_no_row_and_a_background_child_runs_on_its_provider`
(agent_loop.rs) opens the real screen start (`open` -> chat.rs's `ChatSession::new`), whose
subagent output goes to `<HOME>/.zcodium/cli/agents/...`; a helper cannot reach it. It wrote 7
entries in 2 of 3 measured runs.

### Path B compared with path A, as measured

Equal:
- Transcript rows of a prompt and answer (`a_prompt_and_its_answer_on_both_paths`).
- A Read call and its answer (`a_read_call_and_the_answer_on_both_paths`).
- A Write that asks, Allow once (`a_write_that_asks_allowed_once_on_both_paths`).
- Escape while answering (`escape_while_the_model_answers_on_both_paths`).
- A prompt typed during a turn, both sent in the second request (`a_prompt_typed_while_the_model_answers_on_both_paths`).
- `/model local/m2` after a turn: rows, model `m2`, history carried (`a_model_command_after_a_turn_on_both_paths`).
- `/compact` then a turn: rows and message shape (`compact_then_a_turn_on_both_paths`).
- Quit and `-c` (`continue_after_a_restart_on_both_paths`).
- The offered tools, 19 in the same order (`the_first_request_of_a_session_on_both_paths`).
- The first request's messages but the model line (same).
- `Bearer k-test` with a key (`the_key_header_on_both_paths`).
- `echo hi` without a question, `rm -f x.txt` with one (`bash_calls_and_their_questions_on_both_paths`).
- Instruction files, `--no-home-file`, `--system` (`instruction_files_on_both_paths`).
- No project memory extraction request, no memory files (`a_read_call_and_the_answer_on_both_paths`, `the_originals_project_memory_is_off_on_path_b_unless_turned_on`).
- The footer's speed present in the same place (`the_footer_after_an_answer_on_both_paths`).

Different by the original's behaviour:
- No key: A sends no `authorization`, B `Bearer none` (`the_first_request_of_a_session_on_both_paths`; `provider_keyless_probe.ts`: the original refuses an empty key for a personal provider).
- B sends `max_completion_tokens=32000`, A no output limit (`a_prompt_and_its_answer_on_both_paths`, `the_first_request_of_a_session_on_both_paths`; `main_request_limit_probe.ts`).

Different and open:
- The model line of the system message: A `polybius/m`, B `personal:polybius/m` (`the_first_request_of_a_session_on_both_paths`); the original names `providerId/modelId` (read, not probed).
- The footer's speed values differ (A 272.7, B 214.3 tok/s in one run): B's are the runtime's event times, A's the stream's receipt times (`the_footer_after_an_answer_on_both_paths`).
- `/system` typed after the runtime was built does not reach it (no scenario; read in `ensure_runtime`: the prompt is read at the build).
- The environment facts on B are the screen's, not the original's git snapshot (waits on lane t20's port).
- The home data root's name `.zcodium`, to be changed to `.polybius` by the R-ROOT-1 sweep (test files take it from `DATA_ROOT`).

### Probes (run 10)

`project_memory_switch_probe.ts`, `agents_md_probe.ts` (HOME under `lanes/t18/scratch/home`).

### Files (run 10)

`crates/polybius/src/chat_runtime.rs` (`project_memory`, `project_memory_explicitly_on`,
`user_instructions`, `system_prompt`, `env_info`, `ScreenContextSource`),
`crates/polybius/src/chat.rs` (`ensure_runtime`), `crates/polybius/src/chat_runtime_events.rs`
(`stamp`, `turn_epoch_ms`), `crates/polybius/tests/runtime_screen.rs` (5 scenarios, header
recording, `start_env`, `DATA_ROOT`, 2 scenarios changed), `crates/polybius/tests/runtime_loop.rs`
(1 scenario, `DATA_ROOT`), `crates/polybius/tests/{agent_loop,approval,bash_tool,file_tools,tools}.rs`
(`scratch_session`).

## Run 9

Switch unchanged (off by default). Existing polybius tests before the first edit: 152 unit +
106 + 38 + 20 + 3 + 3 + 3 integration, `runtime_loop` 31, 0 failed; at the end the same
counts, 0 failed, none of those files edited except `runtime_loop.rs` (below);
`runtime_loop` 32 (1 new), `runtime_screen` 8 (new file). zc-core 899 passed. Lane t19 broke
the build 0 times; once a build failed inside `zc-adapters` (another lane's edit in progress),
it built again minutes later.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 whole program under a pty | done | `tests/runtime_screen.rs` (8 scenarios) | - | a-e, g, h: transcript rows equal; f: rows 10, 11, 13, 14, 16 differ (B's runtime notice) |
| 2 R-T18-16 | done | `safe_session` (every scenario of `runtime_loop.rs`) | - | `ChatSession::new_with_exec_options` |
| 3 R-T18-17 | done | `a_child_runs_a_command_in_the_background_on_both_paths` (new) | `child_background_probe.ts` | both: child's result `Command running in background with ID: ...`; no request carries the notice |
| 4 output limit | done | `the_request_settings_on_both_paths`, `a_generated_title_after_the_first_prompt_on_both_paths` (both changed), `a_prompt_and_its_answer_on_both_paths` | `main_request_limit_probe.ts` | B main `max_completion_tokens=32000`, B title `max_completion_tokens=5000`; A main none, A title `max_tokens=5000` |
| 5 compaction summary role | done (equal, nothing changed) | `compact_then_a_turn_on_both_paths` | `compact_summary_role_probe.ts` | both: `user` summary after the context reminder, before the agent listing and the prompt |

### 1. The whole program under a pseudo-terminal

`crates/polybius/tests/runtime_screen.rs` starts `env!("CARGO_BIN_EXE_polybius") chat` under
`zc_testkit::pty_driver::PtyDriver` (30 rows, 100 columns) with a cleared environment: `PATH`,
`TERM=xterm-256color`, `LANG=C.UTF-8`, and HOME, TMPDIR, `ZCODE_STORAGE_DIR`, `XKSM_HOME`,
`ZCODE_SESSION_DB_PATH` set to directories of the scenario's scratch directory under
`CARGO_TARGET_TMPDIR` (asserted), `POLYBIUS_MEMORY=off`; cwd = the scratch project. The scripted
server (127.0.0.1, port 0) answers `GET /v1/models`, answers a title request (`This is a
title-generation task`) and a project memory extraction request (`You are now acting as the
memory extraction subagent`) by itself, and gives every other request the next scripted answer.
Every wait has a 30 s deadline on screen content (`READY` = `Type a prompt` in the input box);
the program is ended with Ctrl+U, Ctrl+D (killed after 10 s if it has not exited) and its exit
is waited for; `Drop` kills a program a failed scenario left. Compared: the transcript region
(rows above the input box, less the side grid's header row) with the scratch directory written
`<scratch>` and session ids `sess_<id>`.

| scenario | test | rows |
|---|---|---|
| a prompt, answer | `a_prompt_and_its_answer_on_both_paths` | equal |
| b Read, answer | `a_read_call_and_the_answer_on_both_paths` | equal |
| c Write, Allow once, file exists | `a_write_that_asks_allowed_once_on_both_paths` | equal |
| d Escape while answering | `escape_while_the_model_answers_on_both_paths` | equal |
| e prompt typed during a turn | `a_prompt_typed_while_the_model_answers_on_both_paths` | equal; both send 2 requests, the second carries both prompts |
| f `/model local/m2` after a turn (configured provider, models m1 and m2) | `a_model_command_after_a_turn_on_both_paths` | rows 10, 11, 13, 14, 16 differ: B row 10 `runtime: a new runtime for model m2 (it resumes the session's saved history)` (chat.rs `start_runtime_turn`; A has no runtime), which with its blank row moves the second turn down two rows (A rows 11 `Say two.` and 14 `Two.` = B rows 13 and 16). Both requests name `m2` and carry `Say one.` |
| g `/compact`, then a turn | `compact_then_a_turn_on_both_paths` | equal; both third requests carry the summary |
| h quit, `-c` | `continue_after_a_restart_on_both_paths` | equal (`Resumed session sess_<id>.`); both next requests carry `Say one.` and `One.` |

Defects the whole program showed: none in the screen's transcript. Measured differences outside
the rows: (1) path B sends one project memory extraction request after a turn with tool calls
(scenario b: A 0, B 1), the original's own behaviour (the original's probe of item 3 shows the
same request after its turn); it writes `<scratch HOME>/.zcodium/cli/memories/projects/...`
(scratch). (2) The footer row (not compared): A `gen 375.0 tok/s`, B none in scenario a (the
receipt-time speeds of run 2). 10 runs of `./x test -p polybius --test runtime_screen` in a row:
10 of 10 passed (8 of 8 each); the `./x test` HOME held 0 entries after each run; no `polybius
chat` process left afterwards (pgrep 0).

### 2. R-T18-16: `ChatSession::new_with_exec_options`

`pub fn new_with_exec_options(working_directory, options) -> ChatSession` builds the ports with
`chat_tools_exec::ports_with(options)` only; `agent_output_root` = `agents` beside the options'
`output_root_dir` (else the default root resolved from the options' environment); the web fetch
client gets the options' `process_env` (else the process environment). `new` is unchanged in
behaviour (both go through a private `assemble`). `safe_session` uses it and asserts the agent
root; `runtime_loop` 32 passed, the `./x test` HOME held 0 entries afterwards.

### 3. R-T18-17: the child's background port

`subagent.rs`: `bash_background_lifecycle: config.bash_background_lifecycle.clone()` beside
`embedded_search_branch_enabled`. The original (`child_background_probe.ts`, with `echo done-bg`
and with `sleep 1 && echo done-bg`): the child's tool result `Command running in background with
ID: exec_ID. Output is being written to: .../sess_subagent_agent_ID/call_bg-stdout.log. You will
be notified when it completes. To check interim output, use Read on that file path.`; the child's
session records `background_task_started`, `background_task_updated`, `background_task_completed`
(after its `turn_complete`); the parent's session records none; no later request of the parent
(a second prompt 3 s later) carries a notification and the child is not asked again: the notice
goes to the child's session and is never delivered. Scenario (command `sleep 1 && echo done-bg`):
both paths 4 requests, the child's result as the original's, no request carries a notice.
Measured with `echo done-bg` (not pinned, timing): on both ports the command ended before the
child's second request, which then carried the `[SYSTEM NOTIFICATION - NOT USER INPUT]`
reminder; in the original's runs it ended after it. Note: `./x js` sets TMPDIR to `ref/tmp`, so
the original's background output file went to `$R/ref/tmp/zcode-bash-*/` (the coordinator's
choice in `x`).

### 4. The output limit of requests

`main_request_limit_probe.ts` (the CLI's provider registry runtime, standalone, with the
repository's built-in rule file and a legacy user file declaring provider `local`,
`openai-compatible`, model `m` with no limit; the real app and model adapter against
127.0.0.1): default selection `local/m`; MAIN request fields `enable_thinking=true
max_completion_tokens=32000 model="m" reasoning={"effort":"high"} reasoning_effort="high"
thinking={"type":"enabled"} tool_choice="auto"`. The rule: `resolveNormalRequestMaxOutputTokens`
(the model's `optionSpecs.maxOutputTokens.max`, 32000 from the catch-all model rule `.*` of
`config/provider/zcode-builtin.json`) capped by `contextWindow - estimate - 1000`
(`resolveModelStepMaxOutputTokens`), mapped to `max_completion_tokens` by the API rule of
`openai-chat-completions` (read, not probed: the source of 32000 and the map; the value is
probed). The title request did not come within the probe (title generation off in this app
path); run 8's `title_request_probe.ts` gives `max_completion_tokens=5000`.
Change (chat_runtime.rs): the screen rule's `maxOutputTokens` map always holds
`'max_completion_tokens': maxOutputTokens`; its default max is 32000 (was 32768). Now:
- main request: B `max_completion_tokens=32000` (with `--max-tokens 1000`:
  `max_completion_tokens=1000`); A no output field (with `--max-tokens 1000`:
  `max_completion_tokens=1000`).
- title request: B `max_completion_tokens=5000`, A `max_tokens=5000`.
PATH B NOW SENDS A LIMIT PATH A DOES NOT SEND: that is the original's behaviour.
`the_request_settings_on_both_paths` now asserts B = A's fields plus `max_completion_tokens=32000`
without `--max-tokens`, equal with it; `a_generated_title_after_the_first_prompt_on_both_paths`
asserts B's `max_completion_tokens=5000`. Not changed: the reasoning fields the original's
catch-all rule adds (`enable_thinking`, `reasoning_effort`, `reasoning`, `thinking`): B's screen
rule has the single level `default` (no fields) as since run 1; the original's context window
200000 vs B's default 128000.

### 5. The role of the compaction summary

`compact_summary_role_probe.ts` (`supportsMidConversationSystem` false): request 3 = [0-2]
system, [3] user skills reminder, [4] user context reminder, [5] USER `This session is being
continued from a previous conversation that ran out of context. The summary below covers the
earlier portion of the conversation.\n\nSummary...`, [6] user agent listing, [7] user `Say two.`.
Whole program, both paths: [0] system, [1] user context reminder (`# currentDate`), [2] user
summary (same first sentence), [3] user agent listing, [4] user `Say two.`. Equal on both paths
and in order with the original (the screen has no skills reminder). Nothing changed.

### What path B still does not do (run 9)

- The original's reasoning fields on the screen's own endpoint (item 4).
- Glob and Grep are not among the runtime's tools (run 2).
- `Authorization: Bearer none` without a key (R-T18-3).
- B asks for Bash calls path A runs without asking (the original's risk rule).
- A model switch builds a new runtime (it resumes the saved history: scenario f measured both
  turns carried); the screen shows a notice row A does not show.
- The footer's live speeds are receipt-time speeds.
- MCP through the runtime's own client is through the screen's port (run 8); memory extraction
  requests on B only (the original's).

### Probes (run 9)

`child_background_probe.ts`, `main_request_limit_probe.ts`, `compact_summary_role_probe.ts`
(HOME under `lanes/t18/scratch/`).

### Files (run 9)

`crates/polybius/tests/runtime_screen.rs` (new), `crates/polybius/tests/runtime_loop.rs`
(`safe_session`, 1 new scenario, 2 scenarios changed), `crates/polybius/src/chat_session.rs`
(`new_with_exec_options`, `assemble`), `crates/polybius/src/chat_runtime.rs` (output limit),
`crates/zc-core/src/runtime/methods/subagent.rs` (one field).

## Run 8

Switch unchanged (off by default). Existing polybius tests before the first edit and at the end:
152 unit + 106 + 38 + 20 + 3 + 3 + 3 integration, 0 failed, none edited. `runtime_loop.rs`: 30
before, 31 at the end (1 new), 0 failed. zc-core: 897 passed at the end (895 at the first run;
the 2 more are lane t19's), every existing test unchanged; zc-bootstrap 13 passed. Lane t19 broke
the build 0 times.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 safe scenarios | done | every scenario (`safe_session`, `HomeGuard`) | - | scratch HOME after the scenario file: 0 entries written (the `.keep` placed before is the only entry) |
| 2 background Bash on B (R-T18-15) | done | `a_background_command_ends_and_a_notice_turn_starts_on_both_paths` (changed: asserted B refusal, now asserts B's notice turn) | `background_bash_probe.ts`: lifecycle port: `status=backgrounded`, `Command running in background with ID: ...`, events `tool_call_started,tool_call_result,background_task_started,background_task_updated,background_task_completed`, notice `<task-notification>...<status>completed</status>...`; plain port: error "ExecutionPort does not support the Bash background lifecycle", events `tool_call_started,tool_call_error`, no notice | both: backgrounded result, then a notice turn whose request carries the `[SYSTEM NOTIFICATION - NOT USER INPUT]` reminder with `<status>completed</status>` |
| 3 MCP through the runtime's port (R-T18-14) | done | `one_mcp_tool_call_on_both_paths` (extended: saved row compared) | - | equal saved row: `display {"kind":"mcp_tool","serverName":"standin","toolName":"echo","description":"Echoes the text back."}`, `serialization {"truncated":false,"originalBytes":11,"returnedBytes":11,"budgetStrategy":"truncate"}` |
| 4 message roles | done | `a_reopened_session_continues_on_the_runtime_as_on_path_a`, `the_recall_block_reaches_the_model_as_hook_context_on_the_runtime` (both changed: pinned `system`, now `user`) | `message_roles_probe.ts` | see below |
| 5 child date reminder | done | `the_agent_tool_in_the_foreground_on_both_paths` (changed: pinned the difference, now asserts both) | `child_date_probe.ts`: the child's request [3] is a `user` reminder with `# currentDate\nToday's date is 2026-12-21.` before the prompt [4]; the parent's request carries the same at [4] | both children: `user` `# currentDate` reminder at [1], prompt at [2] |
| 6 title output limit | not done: measured, left | `a_generated_title_after_the_first_prompt_on_both_paths` (unchanged) | `title_request_probe.ts`: with the original's rule for an openai-chat-completions API the title request sends `max_completion_tokens=5000` (and `enable_thinking=false`, `reasoning_effort="none"`, `reasoning={"effort":"none"}`, `thinking={"type":"disabled"}`) | A `max_tokens=5000`; B none (reason below) |
| 7 `/model PROVIDER/MODEL` through the screen | done | `a_typed_model_command_moves_the_next_request_on_both_paths` (new) | - | both: the next request reaches the configured server with `model=m2` and `Bearer k-test`; nothing reaches the old endpoint |

### 1. Safe scenarios

`safe_session(project)` builds every session of the scenario file (both paths; path B's runtime gets
the session's execution port): command output root `<scratch>/roots/storage/cli/exec` (the shell
snapshots live under it: `shell_init_snapshots_dir(output_root)`), Bash temp and cwd capture
`<scratch>/roots/storage/cli/tmp`, subagent output root `<scratch>/roots/storage/cli/agents`
(`ChatSession::agent_output_root`), `ZCODE_STORAGE_DIR` = `<scratch>/roots/storage`, `HOME` and
`TMPDIR` of spawned commands under the scratch directory. Each root is asserted under
`CARGO_TARGET_TMPDIR`. The session database and the memory store are off unless a scenario passes
a scratch one. Path B's storage root and HOME were scratch already. `HomeGuard` lists
`$HOME/.zcodium` at the start of each of the 31 scenarios and asserts at the end that nothing new
appeared. Proof: the compiled scenario binary run with `HOME=lanes/t18/scratch/home-item1-run8`
(holding only `.keep`): 31 passed, 1 entry afterwards (the `.keep`); the `./x test` home: 0.
Defaults that still depend on HOME: `ChatSession::new` builds `chat_tools_exec::ports()` from the
process environment before `with_exec_options` replaces them, and that adapter's constructor starts
`cleanup_stale_shell_init_snapshots` on `$HOME/.zcodium/cli/exec/shell-snapshots` (it reads the
directory and removes snapshots older than 30 days; under `./x test` HOME is empty). It also
computes `default_agent_output_root()` from HOME (no file touched). R-T18-16.

### 2. Background Bash on path B

Not on `AgentRuntimeDeps` as the brief proposed: its struct literals in `agent_runtime.rs`
(`test_deps`) and `methods/subagent.rs` (the child runtime) are other lanes' files and list every
field, so a new field breaks them. The port goes on `AgentRuntimeConfig::bash_background_lifecycle:
Option<HostBashBackgroundLifecycle>` (a newtype over `Arc<dyn BashBackgroundLifecycleExecutionPort>`
with a type-only `Debug`), beside `embedded_search_branch_enabled`; `ToolExecutorOptions` and
`ToolExecutorDeps` carry `bash_background_lifecycle`, filled in `runtime_tools.rs` and
`project_memory_agent.rs` from the config, completed in every literal of `impl_.rs`, `events.rs`,
`permission_rules_persistence.rs`, and read by `call_runner.rs` (was `None`). The screen passes
`session.exec.bash_background` through `ChatRuntimeInput::bash_background_lifecycle`.
`create_app.rs` needed no change (the host sets the config itself, as for the search switch).
Deviation: a child runtime's config is built `..AgentRuntimeConfig::default()` in `subagent.rs`, so
a child on path B still refuses `run_in_background` (the original's child shares the parent's port).

### 4. Message roles

`message_roles_probe.ts` (the original's runtime, hook context + skill port with one skill):
- `supportsMidConversationSystem=false` (the original's catch-all rule `.*` in
  config/provider/zcode-builtin.json): [3] `user` skills reminder, [4] `user` hook context, [5]
  `user` agent listing, [6] `user` prompt.
- `true`: [3] `user` prompt, [4] ONE `system` message holding hook context + agent listing + skills
  reminder.
- The compaction summary: not probed.
Path B's rule now has `false` (the user's configuration declares no such property for the screen's
provider). Both paths now send, request 2 of the recall scenario: A `user` recall reminder, `user`
listing, `user` prompt; B `system` prompt, `user` `<system-reminder>\nUserPromptSubmit hook
additional context: \n#1\n<block>`, `user` listing, `user` prompt. Remaining text difference: B's
hook header line (the original's form). A local chat template that rejects a later system message
no longer sees one from path B in these turns.

### 6. Title output limit: measured, left

The original binds `auxiliaryModelOptions` (`maxOutputTokens=min(5000, max)`); its API rule maps it
to `max_completion_tokens`. Path B binds the same 5000 (title_generation_sidecar.rs), but its model
rule maps `maxOutputTokens` only when the user set `--max-tokens`. Tried: mapping it always. Then
the title request sends `max_completion_tokens=5000` as the original does, but every main request
also sends `max_completion_tokens=32768`, which path A does not send and which
`the_request_settings_on_both_paths` rejects (the original's main request value is not probed).
Reverted. Both texts: A `max_tokens=5000`, B no output field; the original
`max_completion_tokens=5000`.

### What path B still does not do (run 8)

- A child agent's background Bash command (the child runtime's config has no lifecycle port).
- The title request's output limit (item 6).
- The compaction summary's role was not probed.
- `/model` on an already built runtime: the scenario builds the runtime from the options after
  `/model`; the screen's `ensure_runtime` tries `set_model` first and rebuilds when the model is not
  listed; not driven through the private `App`.
- A queued prompt is kept by the screen on both paths (deliberate); `Bearer none` without a key
  (R-T18-3, the original's form).

### Probes (run 8)

`background_bash_probe.ts`, `message_roles_probe.ts`, `child_date_probe.ts`,
`title_request_probe.ts` (all with `HOME=$PWD/lanes/t18/scratch/home`; the two runtime probes with
`--preload ./lanes/t3/sea_stub.ts`).

### Files (run 8)

crates/polybius/src/{chat_runtime.rs, chat.rs, chat_mcp.rs}, crates/polybius/tests/runtime_loop.rs,
crates/zc-core/src/runtime/types.rs, crates/zc-core/src/runtime/helpers/{runtime_tools.rs,
project_memory_agent.rs}, crates/zc-core/src/tool/executor/{types.rs, impl_.rs, call_runner.rs,
events.rs, permission_rules_persistence.rs}; lanes/t18/{STATUS.md, REQUESTS.md}, the four probes,
lanes/t18/scratch/home-item1-run8/.keep.

## Run 7

Switch unchanged (off by default). Existing polybius tests before the first edit and at the end:
152 unit + 106 + 38 + 20 + 3 + 3 + 3 integration (+ tools.rs 3), 0 failed, none edited.
`runtime_loop.rs`: 24 before, 30 at the end (6 new), 0 failed; no existing scenario changed.
Lane t19 broke the build 0 times.
INCIDENT: the first run of the notice scenario ran path A's background `sleep 1` with the default
execution options, which wrote the command's output under the REAL home's
`.zcodium/cli/tmp/zcode-bash-3s0u5A/` (the tool result text in request 2 named it). Not opened,
not removed.
The scenario now sets a scratch `output_root_dir` and HOME, asserted under `CARGO_TARGET_TMPDIR`.
Other existing scenarios that build `ChatSession::new(project)` use the same default options; they
run no background command.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 recall block via hook runner | done | `the_recall_block_reaches_the_model_as_hook_context_on_the_runtime` | `hook_recall_probe.ts`: own `user` message `<system-reminder>\nUserPromptSubmit hook additional context: \n#1\nRECALL-BLOCK for First prompt.\n</system-reminder>` before the agent listing and the prompt; kept in history (request 2 repeats turn 1's); `turn_started.input` is the typed prompt | below |
| 2 MCP through the runtime's port | not done: blocked | - | - | unchanged (per-turn registration); R-T18-14 |
| 3 automatic compaction | done | `automatic_compaction_at_a_full_window_on_both_paths` | not probed (no difference in the shape) | equal: both compact before turn 4 |
| 4 titles | done, one difference | `a_generated_title_after_the_first_prompt_on_both_paths` | read, not probed | equal messages and `/resume` title; A sends `max_tokens=5000`, B none |
| 5 notice turn | not done on B: blocked | `a_background_command_ends_and_a_notice_turn_starts_on_both_paths` | read, not probed | A: notice turn runs; B: `run_in_background` refused; R-T18-15 |
| 6 Agent tool | done, one difference | `the_agent_tool_in_the_foreground_on_both_paths` | not probed | equal result to the parent; A's child request carries a `# currentDate` reminder, B's does not |
| 7 providers under own ids | done (runtime level) | `a_configured_provider_under_its_own_id_on_both_paths` | - | B: `set_model("local/m2")` sends `m2`, `Bearer k-test` to the configured server, history kept; A the same model and key |
| 8 four tools | done, no change needed | (`the_offered_tools_on_both_paths` unchanged) | `four_tools_probe.ts`: with path B's settings 17 tools, none of DeferredToolCall, Task, ToolSearch, WebSearch offered or registered; unset 28, none of the four | B offers none of the four, as the original; A none |
| 9 STATUS correction | done | - | - | see below |

### 1. Recall block (R-T18-13 closed)

`chat_runtime::recall_hook_runner`: `create_in_memory_hook_runner`, one `UserPromptSubmit`
registration whose callback takes the block the turn thread put into `ChatRuntime::recall` and
returns `hookSpecificOutput.additionalContext` (block without trailing whitespace). The runtime
is built as `create_agent_runtime` builds it (`assemble_agent_runtime_deps`, then
`deps.hook_runner = Some(..)` when the memory is on, then `AgentRuntime::new`). The prompt text is
the typed text; `strip_recall_block` stays for sessions saved earlier.
Both texts in request 2 (session two, prompt `lattice code rotation`):
- A: message [0] `user`: `<system-reminder>\nXKS-Memory (local store) recalled ...</system-reminder>`,
  then [1] the agent listing reminder, [2] `user: lattice code rotation`.
- B: [0] `system` prompt, [1] `user: lattice code rotation`, [2] `system`:
  `UserPromptSubmit hook additional context: \n#1\nXKS-Memory (local store) recalled ...` followed
  (same message, after a blank line) by the agent listing. The block itself is equal (header lines
  neutralised). Saved items of both: `User("lattice code rotation")`.
- DIFFERENCE TO THE ORIGINAL: the probe reads at the model executor and sees a `user`
  `<system-reminder>` before the prompt; the port's runtime on the wire sends a `system` message
  after the prompt (the same placement as its agent listing, known since run 2). Not probed at the
  wire level (a probe opens no network connection); the placement is zc-core's.

### 2. MCP through the runtime's port: blocked

The port needs the screen's MCP client; `McpSession::adapter` is private in chat_mcp.rs (not a
lane t18 file). R-T18-14 asks for `pub fn adapter(&self)`. The runtime's `initialize_mcp`
(`methods/mcp.rs` line 305) also needs `config.mcp.servers` non-empty to start; the port would
answer `connect_configured_servers` with the screen's connected state.

### 3. Automatic compaction

Window 100000 on both (A `set_context_window_option`, default setting 95 percent; B
`ChatRuntimeExtras::context_window`); turn 3's answer reports 96000 input tokens. Both: requests
1 to 3 normal, request 4 the compaction request (`CRITICAL: Respond with TEXT ONLY...`), request 5
turn 4. With one earlier turn only, neither compacted (`NotEnoughMessages`). Request 5 texts:
A `user: This session is being continued ...`, `assistant: Three.`, `user: <system-reminder>`
(listing), `user: Say four.`; B `system` prompt, the same summary user message, `assistant:
Three.`, `user: Say four.`, `system` listing (the run 4 placement difference).

### 4. Titles

`ChatRuntimeExtras::titles` (chat.rs: titles not `Off`) sets `title_generation.enabled` when the
session is saved. Title request messages equal on both: `system` = `SESSION_TITLE_SYSTEM_PROMPT`,
`user` = the prompt; both `/resume` rows show `Lattice code rotation`. Difference: top-level
fields A `max_tokens=5000, model="m"`, B `model="m"` only.

### 5. Notice turn

A: 3 requests; request 3 carries the `[SYSTEM NOTIFICATION - NOT USER INPUT]` reminder. B: 2
requests; the Bash result is `ExecutionPort does not support the Bash background lifecycle`
(call_runner.rs line 933 sets `bash_background_lifecycle: None`; the original asks the execution
port, bash.ts line 184, read not probed). R-T18-15.

### 6. Agent tool

3 requests on both (parent, child, parent). Child request: A `system` (agent prompt), `user`
reminder with `# currentDate`, `user: Say how many files there are.`; B `system`, the prompt
only. Result to the parent equal but for the agent id and `duration_ms`:
`Child done.\nagentId: <id> (use SendMessage with to: '<id>' to continue this agent)\n<usage>subagent_tokens: 84 ...`.

### 7. Providers under their own ids

`ChatRuntimeExtras::providers` (chat.rs: `ScreenConfig::registry_providers()`) are registered
after the screen's endpoint; `ChatRuntime::set_model("PROVIDER/MODEL")` binds a registered
provider's model (level: the session's, else the first the model's rule accepts; `local/m9`
refused). NOT VERIFIED: that chat.rs's `/model local/m2` hands `local/m2` (and not `m2`) to
`set_model`; the scenario calls `set_model` directly. Path A side of the scenario runs a turn on
the endpoint the provider resolves to (base URL, `k-test`, `m2`), not through `/model`.

### 8. Four tools

Probe result above. The run 5 list ("33 tools") came from lane t5's probe, which registers every
built-in entry directly; the request never offers the four in either configuration.

### 9. Correction of the run 6 list

"the sampling fields beside a configured reasoning rule" is DONE since run 5
(`the_sampling_settings_beside_a_configured_reasoning_rule_on_both_paths`, passing in run 7); it
was wrongly listed as missing in run 6.

### What path B still does not do (run 7)

- Background Bash commands and therefore notice turns (R-T18-15).
- MCP through the runtime's own port; MCP row fields `display` / `serialization` (R-T18-14,
  R-T18-12).
- Hook context and agent listing go as `system` messages after the prompt (A: `user` reminders
  before it); the child agent's `# currentDate` reminder; the title request's `max_tokens`.
- `/model PROVIDER/MODEL` through the screen not verified end to end (item 7).
- A queued prompt is kept by the screen on both paths (deliberate); `Bearer none` without a key
  (R-T18-3, the original's form).

### Probes (run 7)

`lanes/t18/hook_recall_probe.ts`, `lanes/t18/four_tools_probe.ts`; both run with
`HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`.

### Files (run 7)

chat_runtime.rs (hook runner, `titles`, `providers`, `set_model` provider form), chat.rs (passes
`titles` and `providers`), tests/runtime_loop.rs (6 scenarios and helpers), the two probes,
REQUESTS.md (R-T18-13 closed, R-T18-14, R-T18-15).

## Run 6

Switch unchanged (off by default). Existing polybius tests before the first edit and at the
end: 152 unit + 106 + 38 + 20 + 3 + 3 + 3 integration, 0 failed, none edited;
`runtime_loop.rs` 22 before, 24 at the end (2 new scenarios), 0 failed. Lane t19 broke the
build 0 times. Scenarios changed from a pinned difference to equality:
`always_allow_grants_the_whole_bash_tool_on_both_paths`, `the_offered_tools_on_both_paths`.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 always allow | done | `always_allow_grants_the_whole_bash_tool_on_both_paths`, `permissions_lists_and_removes_the_grant_on_both_paths` | `always_allow_probe.ts`: after an allow with addRules allow Bash (no content), 1 request in total: none for `touch b.txt` in the same turn, none for `touch c.txt` in the next turn (destinations `projectSettings` and `session` alike) | one question on both; `/permissions` lists Bash with the same text, `/permissions remove Bash` gives the same text, and the next Bash call asks again on both ("Permission approved for Bash.") |
| 2 offered tools | done | `the_offered_tools_on_both_paths` | `workflow_gate_probe.ts`: `dynamicWorkflowEnabled` unset or true 28 tools, false 17 (the eleven CreateWorkflow .. ListModels gone, nothing else changes) | equal, 19 tools in the same order: Agent, AskUserQuestion, Bash, Edit, EnterPlanMode, ExitPlanMode, Glob, Grep, Read, Skill, TaskOutput, TaskStop, TodoRead, TodoWrite, WebFetch, Write, SendMessage, ReadSessionContext, ReplyToChannel |
| 3 recall block | no hook path; display fixed | `a_saved_prompt_shows_without_the_recall_block` | not probed (no in-process hook to probe, see below) | B still prepends the block to the prompt text; a reopened transcript strips it from the user row (`chat_store::strip_recall_block`) |
| 4 MCP through the runtime's port | not done | - | - | per-turn registration of tool entries unchanged (run 4) |
| 5 automatic compaction | not done | - | - | no scenario |
| 6 titles, notice turns, subagent | not done | - | - | no scenario |
| 7 configured providers under their own ids | not done | - | - | B still registers `personal:polybius` |

### 1. Always allow (ruling R-T18-6: the screen's rule stays in the screen)

`ScreenBroker::hold_grants(ChatSession)` (`ChatRuntimeExtras::grants`, set by `chat.rs` to the
screen's session). A request for a tool in `ChatSession::project_tool_grants` is allowed by the
broker without the panel, except a Bash line the guarded-mode matcher flags as dangerous (path
A's `SessionGate` rule). An answer that carries whole-tool allow rules is applied to the
session's `project_permission` and stored with `store_project_grant`, exactly as
`ScreenPrompter` does; the rule updates are then taken off the answer, so the runtime keeps no
rule of its own and `/permissions remove` reaches both paths. The test harness builds path B
with a fresh session's grants unless a scenario passes its own.

### 2. Offered tools

`resolved.runtime_config.dynamic_workflow_enabled = Some(false)`: the original's own gate; its
CLI passes false unless `--workflow-mode` enables it (read, not probed). ListModels is one of the
eleven names of `DYNAMIC_WORKFLOW_TOOL_NAMES` (`zc-core/src/tool/handlers/index.rs`), so the
same gate removes it. No tool differs between the paths now.
The original's 33 tools with the search branch off (`lanes/t5/embedded_search_off_probe.ts`)
that path B does not offer: the eleven workflow tools (gate off, no analyzer in this build),
DeferredToolCall, Task, ToolSearch, WebSearch. Why the last four are absent in the screen's
configuration was not established in run 6 (read, not probed: the lane t5 probe's configuration
differs from path B's; Skill is offered on both paths and is not in that list).

### 3. Recall block (R-T18-9)

What exists (read, not probed): the original runs `UserPromptSubmit` hooks before every turn
(`core/src/runtime/methods/turn.ts` lines 551 to 611) and injects their `additionalContexts`
as a `hook_context` system reminder (`injectHookAdditionalContextIntoMessageHistory`; port
`runtime/methods/hooks.rs` line 210). A callback hook (`HookRegistration { callback, event }`)
is registered with `HookRunner.register` (`core/src/hooks/runner.ts` line 48; port
`hooks/runner.rs` line 104), but the runtime's hook runner is private (`agent-runtime.ts` line
173 `private hookRunner`; port `internal.hook_runner`, no public accessor) and is built from the
configuration (`tooling.hookRunner`). The only host input is `pluginHooks` / `hooks` of the
configuration (`HookEventMatchers`: command hooks, run as processes), not an in-process
callback. So a host cannot register an in-process prompt hook: the prepended block stays, and
R-T18-13 asks for the accessor. Display: a reopened session showed the block in the user row
(`restore_items` used the saved text); it is now stripped when the text starts with the
memory's own reminder head (`<system-reminder>` + `XKS-Memory (local store) recalled`), so both
paths show the typed prompt. Limit: a recalled block that itself contains the closing reminder
tag followed by a newline would be cut there.

### What path B still does not do (run 6)

- The recall block as its own message (it is part of the saved prompt text; R-T18-9, R-T18-13).
- MCP through the runtime's own port; MCP row fields `display` / `serialization` (R-T18-12).
- Automatic compaction scenario; titles; notice turns; a foreground subagent scenario.
- The configured providers under their own ids (`/model PROVIDER/MODEL` of a configured
  provider); the sampling fields beside a configured reasoning rule.

### Probes (run 6)

- `lanes/t18/always_allow_probe.ts` (env `DEST`), `lanes/t18/workflow_gate_probe.ts`; both run
  with `HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts`.

### Files (run 6)

chat_runtime_broker.rs (grants), chat_runtime.rs (`grants` extra, workflow gate), chat.rs (passes
the session), chat_store.rs (`strip_recall_block`), tests/runtime_loop.rs (2 scenarios changed to
equality, 2 new, the harness passes grants), the two probes, REQUESTS.md (R-T18-13).

## Run 5

Switch unchanged (off by default). Existing polybius tests before the first edit: 152 unit +
106 + 38 + 20 + 3 + 3 + 3 integration, `runtime_loop.rs` 19, 0 failed. Lane t5's files broke
the build 2 times during run 5 (missing `embedded_search_branch_enabled` field in zc-core,
then mismatched types in zc-core `off_peak/turn.rs`); each time work went on elsewhere.

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 recall block | not possible through `ContextSourcePort` | (`the_memory_recalls_a_turn_and_runs_a_tool_on_both_paths` unchanged) | code, not probed: see below | B keeps the prepended block |
| 2 memory trace | done | `the_memory_stores_the_same_trace_on_both_paths` | - | equal: user, thinking, tool_use (`Read\n{"file_path":...}`), tool_result, assistant |
| 3 sampling beside a reasoning rule | done | `the_sampling_settings_beside_a_configured_reasoning_rule_on_both_paths` | - | equal fields incl. `temperature=0.5`, `top_p=0.9`, `reasoning_effort="high"`, `max_completion_tokens=4096` |
| 4 automatic compaction | not done | - | - | context used for items 5, 6, 8 |
| 5 project `model` key | done (no change needed) | (`a_declared_provider_and_model_on_both_paths` unchanged) | `model_key_probe.ts`: selection `local/m1` | both select `m1`, as the original |
| 5b `registry_providers` | added to `ScreenConfig`; not yet used by path B | - | - | B still registers `personal:polybius` |
| 6 MCP | approval: done; row fields: not possible here | `one_mcp_tool_call_on_both_paths` (statuses added) | - | both asked once: `Permission approved for mcp__standin__echo.` |
| 7 titles, notice turns, subagent | not done | - | - | context used up |
| 8 after commit 1131463 | done, see below | `the_offered_tools_on_both_paths`, `a_reopened_session_continues_on_the_runtime_as_on_path_a`, `always_allow_grants_the_whole_bash_tool_on_both_paths` | - | below |

### 1. The recall block and `ContextSourcePort`

`ContextSourcePort::resolveContextSources` (contracts/src/interfaces/context-source.port.ts)
returns a `ContextSourceSnapshot` (working directory, env info, current date, user
instructions, project context). The runtime calls it once, in `ensureContextInitialized`
(core/src/runtime/methods/context.ts lines 43 to 71: `if (this.contextInitialized) return;`;
port: crates/zc-core/src/runtime/methods/context.rs line 70), and later rebuilds the context
prefix from the cached snapshot (context-refresh.ts). There is no per-turn call and no field
for a per-turn message: a recall block for the current prompt cannot pass through it (it
would be computed before the first prompt and repeated in every request). Path B keeps
prepending the block to the prompt text (R-T18-9 stays open).

### 2. The memory trace

`chat_runtime_events::MemoryTrace` folds the main session's events (`reasoning_delta`,
`text_delta`, `model_complete`, `tool_call_scheduled` with `toolName` and `input`,
`tool_call_result` / `tool_call_error` via the view's `tool_result_of`); `spawn_prompt` stores
its rows after the turn (also for a stopped turn), the response only when no text streamed.
The scenario compares the scratch stores' session files (`XKSM` mirror under the store root)
as a sorted list of (role, text): the files order the turns of one millisecond by name, not by
time, so the order is not compared.

### 3. Sampling beside a reasoning rule

`splice_map_fields` puts `'temperature'` and `'top_p'` in front of the rule's
`maxOutputTokens` map when it is one map literal (else the level map; else unchanged).

### 5. The project file's `model` key (R-T18-10)

Probe `lanes/t18/model_key_probe.ts` (scratch HOME): `createConfig` with the user file and
the project gives `model` undefined (the runtime configuration carries no model from either
file); the legacy importer that seeds the standalone CLI's personal provider repository gives
`defaultModelSelection {"providerId":"local","modelId":"m1"}` from the user file;
`importLegacyCliConfiguredDefault({model:"local/m2"})` would give m2 but is only applied to the
user file. The original selects m1, as path A does: no step is missing in chat_config.rs.
`ScreenConfig::registry_providers()` was added (returns `zc_provider::resolver::Provider`; the
`zc_provider::registry::Provider` path of the request is a private `use` and does not compile).
Path B does not yet register them under their own ids (not done this run).

### 6. MCP

Approval: both paths ask once for `mcp__standin__echo` (statuses printed and asserted equal).
Row fields: path A sets `display` / `serialization` on the saved part from
`McpSession::result_fields`. On path B the runtime saves the part from the tool entry's
handler result, and `ToolHandler` returns a `Value` only (zc-core tool/types.rs line 842), so a
host-registered entry cannot attach `display`; request R-T18-12.

### 8. After commit 1131463

- (a) `complete_bash_entry` removed. The runtime's Bash entry carries both resolvers; path B
  drops the rule policy (`whole_tool_bash_grants`), and the broker (`chat_runtime_broker.rs`)
  replaces the runtime's suggested updates with `chat_approval::tool_wide_permission_updates`
  (B's events showed `suggestedPermissionUpdates [{"toolName":"Bash","ruleContent":"touch
  a.txt"}]`). Measured: with the project update alone the second Bash call (`touch b.txt`)
  still asked on B (A: `["Permission approved for this project for Bash."]`, B: the same plus
  `"Permission approved for Bash."`). Returning the grant also as
  `session_permission_updates` was tried and measured: no change (removed again). OPEN: the
  cause (B's runtime keeps asking `High risk tools require explicit approval` for a second
  Bash command after a whole-tool project grant) is not found; the scenario
  `always_allow_grants_the_whole_bash_tool_on_both_paths` pins A 1 ask, B 2 asks.
- (b) `embedded_search_branch_enabled = Some(false)`. Both offer Glob and Grep; the listing's
  Explore line is equal: `(Tools: Glob, Grep, Read, Bash, WebFetch, WebSearch, TodoWrite)`.
  THE TOOL LISTS ARE NOT EQUAL: B offers A's 19 tools in A's order followed by 11 more:
  CreateWorkflow, AmendWorkflow, SaveWorkflow, EvalWorkflowSnippet, ListWorkflowRuns,
  GetWorkflowRun, ResumeWorkflowRun, ResolveWorkflowQuestion, FillWorkflowHole,
  ListSavedWorkflows, ListModels. The scenario pins exactly this. No Glob or Grep call was
  run on B (the call runner still passes None for the switch).
- (c) R-T18-8 settled: the listing is in B's request after the reopen as a `system` message
  (the scenario's comparison dropped system messages); A sends it as a `user` message
  starting `<system-reminder>`. Both texts carry the same Explore line (above). Asserted.
- Deviation: `a_runtime_turn_is_saved_in_the_screens_database_as_path_a_saves_it` pinned the
  old listing difference (`(Tools: Read, Bash` on B) and failed once B offered Glob and Grep;
  it now asserts the equal listing and equal items (an existing test edited beyond the two
  named, because item 8b removed the difference it pinned). `Panel::answer` in the test file
  now uses the keys up to the first `return`/`escape` per prompt (every earlier script has
  one `return`, so their behaviour is unchanged).
- (d) Correction of run 4: the runtime's MCP startup is not gated (turn_loop.rs calls
  `initialize_mcp` and `refresh_mcp_tools_if_changed`; the header comment was stale). The
  screen keeps its own MCP session so a project's server waits for the user's word.

### What path B still does not do (run 5)

- The recall block as its own message (R-T18-9); MCP `display` / `serialization` on the saved
  part (R-T18-12); the configuration's providers under their own ids; the 11 extra tools.
- Automatic compaction scenario, titles, notice turns, a subagent scenario (items 4 and 7).

## Run 4

Switch unchanged (off by default). Existing polybius tests before the first edit and at the
end: 152 unit + 106 + 38 + 20 + 3 + 3 + 3 integration, 0 failed (no existing test edited);
`runtime_loop.rs` 13 before, 19 at the end (6 new scenarios), 0 failed. Lane m1 / other lanes
broke the build 0 times in run 4. No probe was written in run 4 (see Deviations).

| item | state | scenario | both paths now |
|---|---|---|---|
| 0 notice | done | `the_rebuilt_runtime_notice_says_what_happens_to_the_history` | `chat_runtime::rebuilt_runtime_notice`: "(it resumes the session's saved history)" with saved messages, "(its history starts empty: nothing saved)" without |
| 1 configuration | done | `a_declared_provider_and_model_on_both_paths` | one request each to the declared endpoint, model `m1`, `Bearer k-test`; equal top-level fields incl. the reasoning fields and `max_completion_tokens=4096` |
| 2 /compact | done (manual); automatic: present, no scenario | `compact_then_a_turn_on_both_paths` | answer `Compacted` on both, equal screens (separator row), request 3 carries the summary on both |
| 3 memory | done | `the_memory_recalls_a_turn_and_runs_a_tool_on_both_paths` | recall in request 2, dim row "memory: 2 earlier turns recalled" on both, 5 memory tools offered, MemoryStats text returned |
| 4 MCP | done | `one_mcp_tool_call_on_both_paths` | `mcp__standin__echo` offered, stand-in got `tools/call`, `echo: hello` returned on both |
| 5 skills | done | `one_skill_listed_and_loaded_on_both_paths` | listing in request 1, `ALPHA-BODY steps.` after the Skill call on both |
| 6 titles, notice turns, subagent | not done | - | context used up |

### 1. Configuration

`ChatRuntimeExtras::config_env` (`Some(env)`: `create_config` with `skip_user_config: false`,
the process environment, the scratch or real home), `api_type`, `headers`, `context_window`,
`reasoning`, `max_output_tokens`; `chat_runtime::configure_extras` fills them from the screen's
`ScreenConfig` and `options.endpoint` (after `configure_options`, so `--base-url` / `--model`
win as on path A). The selection names the configured level (`model_selection_at`,
`ChatRuntimeExtras::reasoning_level`); the model rule carries the configured levels and both
option maps. The screen passes `std::env::vars()` and `ScreenConfig::home_dir()`.
Difference: the provider id is `personal:polybius`, not the declared one (`local`); the request
does not carry it (R-T18-10). With a reasoning rule the sampling fields (`--temperature`,
`--top-p`) are not added (one option map per option). Measured, not pinned: the project file's
`model` key does not change the selection on path A (R-T18-10), so the scenario's project file
override does not reach the request on either path.

### 2. Compaction

Path B `/compact [instructions]`: `ensure_runtime` (split out of `start_runtime_turn`), the
local running separator row (`begin_compaction`), `ChatRuntime::spawn_compact` submits the line
to the facade (turn.rs `parse_compact_command` -> `execute_manual_compact`), the view turns
`compact_started` / `compact_completed` / `compact_failed` into `CompactionEvent::Progress`, the
end is `CompactionEvent::Ended` with `TurnResult::response`. Request differences (both texts):
- request 1 and 2: A `user: <system-reminder>` (agent listing) then `user: Say one.`; B
  `system: You are ZCode, ...`, `user: Say one.`, `system: Available agent types ...` (known
  since run 2; the test's path A has no system prompt).
- request 2 (the compaction request): A 4 messages (reminder, prompt, `assistant: One.`,
  `user: CRITICAL: Respond with TEXT ONLY...`); B 5 (system, prompt, listing system, answer,
  the same CRITICAL user message).
- request 3: A `user: This session is being continued ... Summary: The user asked for one; it
  was given. ...`, `user: <system-reminder>` (listing), `user: Say two.`; B `system: You are
  ZCode...`, the same summary user message, `user: Say two.`, `system: Available agent types`.
Automatic compaction: turn_loop.rs line 249 calls `compact::auto_compact_if_needed` on every
round (the header's "GATED ... absent", lines 18 to 20, is stale: R-T18-11). Path B therefore
compacts by itself at the runtime's threshold (context window of the model rule: the
configured window or 128000); not covered by a scenario in run 4.

### 3. Memory

`ChatRuntimeExtras::memory` (the screen passes `session.memory`, off with `--no-memory` /
`POLYBIUS_MEMORY=off` as on path A). Build: `Memory::entries()` registered in the runtime's tool
registry. Turn thread: `context` -> `NetEvent::Recalled` (the dim row) and the prompt; the
user prompt and the turn's `TurnResult::response` are stored. Differences: A sends the block as
its own user message before the prompt, B prepends it to the prompt text (R-T18-9); B does not
store the trace roles (ToolUse, ToolResult, Thinking). Both stores counted 5 memories after the
scenario.

### 4. MCP

`ChatRuntimeExtras::mcp` (the screen passes `session.mcp`, started by path A's
`start_mcp_from`, so a project-declared server still waits for the user's word). Before every
turn `refresh_mcp_tools` waits for the connects and registers `McpSession::tool_entries()` when
the revision changed. The runtime's `mcp_port` stays `None` (its own MCP initialisation is gated
in turn_loop.rs, header line 21). Not done: the MCP row's `display` / `serialization` fields
path A adds (`chat_tools.rs` line 629) are not added on path B.

### 5. Skills

`ChatRuntimeExtras::skill_port` -> `ZCodeAppOptions::skill_port` (create_app.rs
`resolve_skill_port` uses it when the configuration enables skills). The screen passes
`session.skills`.

### Deviations (run 4)

- No probe of the original: every scenario compares path B with path A; no expected value of
  the original was needed beyond those of runs 1 to 3. The project-file `model` precedence is
  open (R-T18-10).
- The MCP scenario grants an approval with the Write scenario's keys; whether each path asked
  was not recorded.

### What path B still does not do (run 4)

- Glob and Grep (R-T18-7); the agent listing after a reopen (R-T18-8).
- The configured provider's own id; the sampling fields beside a configured reasoning rule.
- The recall block as its own message (R-T18-9); the memory trace roles.
- MCP row fields `display` / `serialization`.
- Titles, notice turns, a subagent scenario; history shared between the paths in one run.

### Files (run 4)

chat_runtime.rs (extras, `configure_extras`, `rebuilt_runtime_notice`, `model_selection_at`,
`spawn_compact`, memory and MCP registration), chat_runtime_events.rs (compaction rows),
chat.rs (`ensure_runtime` / `run_runtime_prompt`, `/compact` on the runtime, the extras),
tests/runtime_loop.rs (6 scenarios), lanes/t18/REQUESTS.md (R-T18-9 to 11).

## Run 3

Switch unchanged (off by default). Existing polybius tests before the first edit and at the
end: 152 unit + 106 + 38 + 20 + 3 + 3 + 3 integration, 0 failed; `runtime_loop.rs` 8 before,
13 at the end (5 new scenarios), 0 failed. Lane m1's files did not break the build during run 3
(0 times).

| item | state | scenario | the original (probe) | both paths now |
|---|---|---|---|---|
| 1 flake | done | `escape_while_the_model_answers_on_both_paths` | - | Escape waits for the whole body (`Script::escape_at`); 20 of 20 runs of the file while a release build of polybius ran beside it |
| 2 queued prompt | done | `a_queued_prompt_runs_as_the_next_turn_on_both_paths` | `queue_probe.ts`: admission `queued`, `queueLength 1`; 1 request (text only) or 2 (tool call after the pause), the prompt in none; no event in 2 s after `turn_complete`: DROPPED | the screen keeps it on both paths: 3 requests each, the prompt first in request 3 |
| 3 Bash approval | done (interim) | `a_read_only_command_runs_and_a_removal_asks_on_both_paths` | `bash_permission_probe.ts`: build mode `echo hi` 0 questions, `rm -f x.txt` 1 (`mode.build.highRisk`) | equal: `echo hi` 0 on both, `rm -f x.txt` asks on both with equal panel statuses |
| 4 Glob and Grep | not possible in lane t18 | `the_offered_tools_on_both_paths` | selected only by the constant `ENABLE_EMBEDDED_SEARCH_BRANCH` (or Bash unavailable) | differ: A offers Glob and Grep, B does not (R-T18-7) |
| 5 reopen into the runtime | done, one difference | `a_reopened_session_continues_on_the_runtime_as_on_path_a` | `resume_probe.ts`: request 2 = turn 1's 3 reminders, `First prompt.`, `First answer.`, `Second prompt.` | B's request 2 carries turn 1 (`resume_from_store` at the first user execution); equal to A's but for the agent listing reminder A sends and B does not (R-T18-8) |
| 6 model change | done | `a_model_switch_keeps_the_history_on_the_runtime` | `model_switch_probe.ts`: `setModel` to `m2` with `reasoningLevel default` works, request 2 to `m2` with turn 1; without a level `setModel` throws "Reasoning level is required" | B: `ChatRuntime::set_model("m2")`, request 2 `model="m2"` with `assistant: One.`; `m3` (not listed) refused |
| 7 R-T18-3 | closed | (`the_request_settings_on_both_paths` unchanged) | `provider_keyless_probe.ts`: empty, blank, missing key and missing access all `required-field-missing`; `none` resolves | unchanged: A no header, B `Bearer none` (the original's form) |
| 8 compact, titles, notice turns | not done | | not probed | path B does none of them |

### Changes (run 3)

- chat_runtime.rs: `ChatRuntimeExtras::models` (other models listed in `personalModelIds`) and
  `::resume`; every selection carries `options.reasoningLevel = "default"` (`model_selection`,
  `REASONING_LEVEL`); `ChatRuntime::set_model` (`setSessionModelSelection`, validated against the
  registry); `complete_bash_entry` (interim for R-T18-6); the facade's
  `prepare_user_execution_boundary` runs `resume_from_store` once when `resume` is set
  (create-app.ts `prepareResume`); `held_after_turn`.
- chat.rs: `runtime_held` (prompts queued during a runtime turn, kept by the screen, started by
  `after_turn`; the queue panel shows them once the runtime's queue is empty); a runtime for a
  new or reopened session id; `/model` binds the session with `set_model` (a new runtime only
  when the model is not listed); extras `models` (the screen's model list) and `resume` (the
  session has saved messages).
- tests/runtime_loop.rs: `Script::escape_at`, the escape scenario sets it; 5 new scenarios.
- Probes: lanes/t18/queue_probe.ts (TOOL=1 variant), bash_permission_probe.ts,
  provider_keyless_probe.ts, model_switch_probe.ts (LEVEL, LEVEL2), resume_probe.ts.

### Deviations (run 3)

- Item 2: the screen keeps a prompt the original drops (the README's deliberate difference, now
  on both paths).
- Item 3: `complete_bash_entry` re-registers the runtime's Bash entry with
  `resolve_bash_permission_capability` (the original's entry field) until R-T18-6 is done.

## What path B still does not do (run 3)

- Glob and Grep (R-T18-7).
- After a reopen, the agent listing reminder of the saved turns (R-T18-8).
- `Authorization: Bearer none` without a key (the original's behaviour, R-T18-3 closed).
- Compaction (`/compact`), title generation, notice turns, built-in memory, subagents (untested),
  MCP, skills, the configured provider path (`ScreenModel`) beyond base URL and key.
- History shared between the paths in one screen run.

---

# Run 2 (kept for the record)

## Result

The switch is unchanged (`--runtime` of `polybius chat`, or `POLYBIUS_RUNTIME=1`; off by
default; EXPERIMENTAL). With it off nothing of path B is built and the screen behaves as before
(no existing function changed its behaviour; the existing tests pass unedited).

Existing polybius tests before the first edit of run 2: 152 unit + 106 + 38 + 20 + 3 + 3 + 3
integration, 0 failed; `runtime_loop.rs` 4 (3 passed, 1 failed in the first full run:
`escape_while_the_model_answers_on_both_paths` at line 623; it passed alone and in every later
run: a timing flake under load, not touched). End of run 2: see the report (equal counts).

## Run 2 items

| item | state | scenario in tests/runtime_loop.rs | result |
|---|---|---|---|
| 1 saving | done | `a_runtime_turn_is_saved_in_the_screens_database_as_path_a_saves_it` | equal, one listed difference |
| 2 tool rows | done | `tool_rows_carry_input_and_result_on_both_paths` | equal |
| 3 copy type | done | (all scenarios run through `SessionEventApplier::apply_event`) | equal |
| 4 input during a turn | done | `a_prompt_sent_while_the_model_answers_on_both_paths` | differs as the original does (below) |
| 5 request settings | done | `the_request_settings_on_both_paths` | equal fields; `Bearer none` stays (R-T18-3) |
| 6a footer statistics | done | visible in every scenario's row 28 | B shows prompt and gen speed (receipt times) |
| 6b reopen INTO the runtime | not done | | |

### 1. Saving

`ScreenStore::sqlite()` (the one addition to chat_store.rs) hands the screen's open
`SqliteSessionStore` to the runtime as `session_store` (`ChatRuntimeExtras::session_store`;
`chat.rs` passes `session.store`; saving off: `None`, nothing saved, as on path A). Scenario:
one Read then the answer, both paths each into a scratch database, read back through the
screen's own functions:
- `ScreenStore::load(id).items` (Read file state's times and revision neutralised): equal but
  for the agent listing reminder: A `(Tools: Glob, Grep, Read, Bash, WebFetch, WebSearch,
  TodoWrite)`, B `(Tools: Read, Bash, WebFetch, WebSearch, TodoWrite)` (the runtime's tool set
  has no Glob and no Grep; path A has the dedicated tools by the user's order).
- Messages and parts (`messages(id)`): equal: `user, user, assistant tool-calls tokens
  {total 62, input 50, output 12} [step-start tool step-finish], assistant stop tokens {total
  84, input 80, output 4} [step-start text step-finish]`.
- Usage (`query_task_usage`): equal: `totalTokens 96, inputTokens 80, outputTokens 16,
  modelRequestCount 2, inputBaselineBySource {main_turn: 80}`.
- Reverse proof: the B session found by `latest_session` (as `--continue`), reopened with
  `chat::reopen_session`: transcript rows 0 to 19 equal to the rows before the reopen; only the
  footer differs (`84 (0%)` before, empty after, as on path A after a reopen).

### 2. Tool rows

`RuntimeView` keeps each call's input (`tool_call_scheduled.input`) and the model's result
(`tool_call_result.result.content`, an error when `success` is false; `tool_call_error`'s
message) and puts them into `ToolCall::input` / `ToolCall::result`; a completed Bash or
TaskOutput row shows the returned text (the screen's rule BRIEF-24, as `chat_parts`'s
`show_full_output`). Scenario: Read then Bash (`echo hi`) then the answer. Both paths:
`Read input={file_path: <project>/notes.txt} result=Some(content "1\thello\n2\t", is_error
false)`, `Bash input={command: "echo hi", description: "Say hi"} result=Some(content "hi")`;
the unfolded screen (F3 on) rows 0 to 29 equal.
- Difference found and handled in the scenario: B asks for the Bash call ("High risk tools
  require explicit approval"), A runs `echo hi` without asking; the scenario grants it (up up
  return). The first run's test helper gave B no execution port (`ExecutionPort is not
  configured for Bash tool`); it now passes the session's own port, as `chat.rs` does.

### 3. The copy type

`RuntimeTuiState` implements `SessionEventApplierInput` (`copy` = `default_tui_copy()`,
`getMainSessionId` = the session, `setLastEvent` kept in `last_event`); `RuntimeView::apply`
calls `SessionEventApplier::apply_event`. The reproduction of the pipeline is gone.

### 4. Input while a turn runs

`ChatRuntime::send_input` (thread `polybius-runtime-input-<turn>-<n>`, joined in the test)
calls the facade's `send_input` with `delivery: auto` and the active turn id as
`expectedTurnId` (app-submit.ts `submitDuringActiveTurn`); the answer comes back as
`NetEvent::RuntimeInput`: status `Input queued.` / `Input queued (n pending).` / `Input not
queued: <reason>.` (the text goes back into the input box); `StartedTurn` (the session went idle
meanwhile) opens a turn on the screen. The queue panel (`ui.queued`) shows the reducer's
`queuedInputs`. `steer_turn` is not called: the original's submit path calls only `sendInput`.
Scenario (first request answers text, pauses while the prompt is sent, then calls Read; then
two answers):
- A: 3 requests; the sent prompt is first in request 3 (it starts the next turn after the
  completed one: `queue_after_turn`); rows show `Second prompt.` and `Second answer.`.
- B: admission `Queued { queue_length: 1 }`; the panel shows `["Second prompt."]` during the
  turn and `[]` after `turn_complete` (app-events.ts `setQueuedInputs([])`); 2 requests, the
  prompt in none of them; no event within 1 s after the end. The runtime drops it.
- THE DIFFERENCE THAT STAYS: path A keeps queued input and runs it after the turn; the
  original (path B) clears its queue at the turn's end and the prompt is lost (measured on the
  port; whether the TypeScript runtime drains it at `queue_auto_drain` was not run here).

### 5. The request's settings

The endpoint's `maxOutputTokens` option map carries the user's settings into every body
(`sampling_option_map`: `temperature`, `top_p`, and with `--max-tokens` `max_completion_tokens
= maxOutputTokens` with the option's maximum = the user's value). Scenario, one request each,
top-level fields other than messages and tools, sorted:
- none / key / temperature 0.5 / top_p 0.9 / max_tokens 1000: equal sets (`model="m"`,
  `tool_choice="auto"`, `stream=true`, `stream_options={"include_usage":true}`, plus
  `temperature=0.5` / `top_p=0.9` / `max_completion_tokens=1000`). Order differs (B's option
  fields come after `stream_options`; A's after `model`); JSON order is not meaning.
- `authorization`: key set: both `Bearer k-test`. No key: A sends none (`""`), B `Bearer none`
  (the resolver refuses an empty key: R-T18-3). STAYS.
- Reasoning effort: on the plain endpoint path A answers `/effort` with "Reasoning effort
  selection is not available for the current model." and sends nothing; B's option
  `reasoningLevel` has the single value `default` mapped to nothing: equal (no field).
- Model: after `/model` the screen builds a new runtime for the new model (`chat.rs`
  `start_runtime_turn`, a notice says its history starts empty); the scenario's second
  runtime sends `model="m2"` (bodies: `"m"`, `"m2"`). Rebinding the built runtime with
  `setSessionModelSelection` (create-app.ts) to a second model listed in the provider's
  `personalModelIds` was measured to fail the next turn with `Model creation failed`; not
  investigated further (zc-core / zc-bootstrap).

### 6a. The footer's live statistics

The session events carry no per-delta milliseconds; `RuntimeView::stamp` sets the reply's
`head_ms` (stream `start`), `first_ms`, `answer_ms`, `pieces`, `last_ms` from the times the
screen applies `model_streaming` events, counted from the turn's start. Footer row 28 now:
- A: `enter send  f3 thinking  / commands  prompt ~40 new in 0.0 s  43 (0%)`
- B: `/ commands  prompt ~40 new in 0.0 s  gen 500.0 tok/s  43 (0%)`
  (B's speeds are those of the screen's receipt, not of the server's stream; the row's left
  part differs in width as before.)

## What path B still does not do (compared with path A)

- Reopening INTO the runtime (`--continue`, `/resume`, `resume_from_store`): the runtime starts
  empty each screen run; its turns are saved and the screen reopens them (item 1).
- History shared between the paths in one screen run.
- A queued prompt is dropped at the end of the turn (item 4).
- `Authorization: Bearer none` without a key (R-T18-3).
- A model switch starts a new runtime with empty history (item 5).
- Compaction, built-in memory, subagents (untested), MCP, skills, notice turns, title
  generation, the configured provider path (`ScreenModel`) beyond base URL and key.
- Glob and Grep are not among the runtime's tools.
- B asks for Bash calls that path A runs without asking (the original's risk rule).

## Files

| file | run 2 |
|---|---|
| chat_runtime.rs | `ChatRuntimeExtras` (session store, sampling), `build_chat_runtime_with`, `send_input`, `RuntimeInputOutcome`, `set_screen_turn`, `model`, `sampling_option_map` |
| chat_runtime_events.rs | `SessionEventApplier`, tool input and result, `queued_texts`, `stamp` |
| chat.rs | session store and sampling into the runtime, `send_runtime_input`, `runtime_input`, queue panel from the runtime, rebuild on a model change |
| chat_client.rs | `NetEvent::RuntimeInput` |
| chat_state.rs | `RuntimeInput` ignored by `Conversation::apply`, carried by `renumbered` |
| chat_store.rs | `ScreenStore::sqlite` only |
| tests/runtime_loop.rs | 4 new scenarios (8 in all); helpers generalised (the 4 old tests unedited) |

## Deviations

- A cancelled permission request is answered `deny` (as run 1).
- The footer's B speeds are receipt-time speeds (item 6a).

## WAITS ON gates

None.
