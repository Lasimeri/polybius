# Lane t3 status

## The `/resume` menu (user's order relayed 2026-12-02): BUILT AND TESTED (STOP: report)

Every file of this piece is `done` (unwrapped, 0 diagnostics, clippy-mine 0 findings, fmt-mine
clean, 0 non-ASCII characters, its tests pass); nothing is wrapped.

### Pinned on the original (`lanes/t3/resume_menu_probe.ts`)
Run: `env -i HOME=$PWD/lanes/t3/scratch/resume-menu-probe/home PATH=$PATH TERM=dumb ./x js
lanes/t3/resume_menu_probe.ts`; TuiApp at 100 x 34 fed the CLI's own `buildSessionSelection`
for seven placeholder sessions, then none; frames in
`lanes/t3/scratch/resume-menu-probe/frames.txt`. Facts:
- `/resume` without an argument (command-center/create.ts: only `rawName === "resume"`, so
  `/continue` alone reopens the newest and opens no menu): the transcript gets the user row
  `/resume` and the answer `Select a session to resume.`; a panel opens ABOVE the input box (the
  input box stays, `placement: "composer"`): bordered box titled `Resume Session`, height 11
  (4 chrome + 7), padding 1; rows: blank, `Choose a session to resume.`, `filter: - | Type to
  filter, Up/Down choose, Enter resumes, Esc cancels` (`filter: <typed>` while filtering), then at
  most 5 item rows: `> ` (selected, accent) or two spaces, the primary (title, else the id), and
  right-aligned the detail `<secondary>  (<meta>)` cut to 55% of the content width with `...`
  (secondary = `shortId(id) | directory`, shortId = first 15 characters + `...` when over 18;
  meta = `YYYY-MM-DD HH:MM | root` or `fork of <shortId>`, UTC; at width 100 the meta is cut away).
- Order: `listZCodeSessions({directory, limit: 50})` (the port's `ScreenStore::list_sessions`).
- Keys (app-selection-keyboard.ts): Up/Down move, clamped at both ends (P3b); the window keeps
  the selection as its last row once past five (P3: gamma to eta, `> eta`); a printable key
  appends to the filter and selects the first row (case-insensitive substring over primary,
  secondary, meta, command and keywords = directory, title, parent id; `ta` -> beta, delta, zeta,
  eta); Backspace removes one character; Ctrl+U clears the filter (status `Selection filter
  cleared.`); no match: the empty text `No saved sessions found for this directory.` (warning
  colour) in place of the rows, Enter then keeps the panel (status `No matching item to
  select.`); Enter submits the item's command `/resume <id>` (P7: the transcript shows it as a
  user row) and closes the panel (status `Selected <primary>.`); Esc closes it (status
  `Selection cancelled.`), the transcript keeps the `/resume` row and its answer.
- Mouse: none. A click on the row `delta` (x 5, y 21) changed nothing and submitted nothing.
- Empty list: the same panel with `No saved sessions found for this directory.`; Enter keeps it,
  Esc closes it.
- `--resume` without a value: the CLI refuses before starting: `Option '--resume <value>'
  argument missing` (`parseGlobalArgs`); `--resume sess_x` -> `{resume: "sess_x"}`.
- Checkpoints (source-read, command-center/create.ts lines 249 and 263; not run): the original
  ALSO offers this picker for `/rewind` and `/fork` without an argument
  (`buildCheckpointSelection`: title `Rewind To Checkpoint` / `Fork From Checkpoint`, prompt
  `Choose a checkpoint to rewind to.` / `fork from.`, help `Type to filter, Up/Down choose, Enter
  rewind to, Esc cancels`, empty `No workspace checkpoints are available yet.`, rows: preview,
  shortId, `<n> file(s) | <time>[ | compact ...]`). Not to be built in this run (order).

### Pinned again for the tests (`lanes/t3/resume_menu_frames_probe.ts`)
Run: `env -i HOME=$PWD/lanes/t3/scratch/resume-menu-frames/home PATH=$PATH TERM=dumb ./x js
lanes/t3/resume_menu_frames_probe.ts`; frames in `lanes/t3/scratch/resume-menu-frames/frames.txt`
(276 rows). The sessions are exactly the ones the Rust tests save: ROOT sessions (the first
probe made delta a fork, whose parent id `sess_probe_01_alpha` matched the filter `ph`) with ids
`sess_probe_0N_<title>`, five (alpha to epsilon) or seven (to eta), newest first; the directory's
longest prefix of 10 characters or more is masked as `#` in every row. Frames: A1 open, A2 Esc
(the transcript keeps `/resume` and `Select a session to resume.`), A3 Down twice, A4 Enter
(SUBMIT `/resume sess_probe_03_gamma`); B1 filter `ph` (alpha only), B2 Backspace (`p`: all
five, every id holds `probe`), B3 Ctrl+U, B4 `zzz` (the empty text), B5 Enter on no row (same
box); C1 seven rows Down six times (gamma to eta, `> eta`), C2 Down once more (unchanged), C3 Up
five times (`> beta`, window back at alpha); D1 to D3 no session; E1 width 60 (content 54): the
helper line wraps in two and the ORIGINAL DRAWS IT OVER THE PROMPT ROW (`filter:a-s|sType to
filter, Up/Down choose, Enter`: the prompt's letters show through the helper's spaces), the five
rows stay, the detail is 29 columns (`sess_probe_01_a... | /medi...`).

### Built
- zc-tui `types.rs` (from the one-line skeleton; part of types.ts): `TuiSelectionPlacement`,
  `TuiSelectionItem` (no `input`, no `pending`: named), `TuiSelection`. `app_model.rs`:
  `SelectionState { selection, filter, selected_index }`. `app_selection_state.rs`:
  `create_selection_state`. `app_selection_keyboard.rs`: `filter_selection_items` (matchesText
  over primary, secondary, meta, command, keywords), `SelectionItemWindow`,
  `visible_selection_item_window` (borrowed slice, generic), `handle_selection_key` (Escape, Up,
  Down, Backspace, Ctrl+U, Enter, printable; `submit_selected_item` with the disabled reason),
  the status texts as constants; input and pending modes named as not ported; Backspace pops one
  character (the original's `slice(0, -1)` would split a surrogate pair: named).
  `app_selection_panel.rs`: `SelectionPanelView`, `SelectionPanelRow::{Text, Item}`,
  `FittedSelectionRow`, `selection_panel`, `selection_helper_text`, `selection_row_detail`,
  `fit_selection_row`, `primary_column_budget` (the original's inline expression, named),
  `detail_column_budget`, `normalize_selection_content_width`, the constants.
- polybius `chat_view.rs`: `ResumeMenu { state, current }`, `Ui::resume_menu`,
  `CURRENT_SESSION_MARK` (`  current`), the menu drawn ABOVE the input box (which stays) as a
  `Border::Single` accent box titled `Resume Session` (no spaces: `+-Resume Session-`), padding
  1, 11 rows, one row of margin, before the command panel and the queue panel; hidden while
  `Ui::panel` (approval, server question) replaces the input box; the child view's warning row
  also shows while the menu is open (`pendingMain`). Text rows wrap by words; the list keeps its
  rows and the prompt and helper keep their last lines in what is left of 7.
- polybius `chat.rs`: `RESUME_MENU_TITLE/PROMPT/HELP/EMPTY/ANSWER/LIMIT`, `resume_selection`
  (`buildSessionSelection`: lane t2's `session_selection_items` plus keywords directory, title,
  parent id), `resume_menu(session)`, `resume_menu_command(name, argument, chat, session) ->
  Option<ResumeMenu>` (the screen asks it before `session_command`), `ResumeMenuKey { status,
  command }`, `resume_menu_key(ui, key)`; `ChatOptions::resume_menu`; `parse_args`: `--resume`
  followed by nothing or by an option sets it (conflict with `-c` and the unsaved run refused as
  for `--resume ID`); `open_screen` opens the menu at start; `open_start_store` refuses a
  database that cannot be opened for it, as for `--resume ID`; `App::key`: after the approval
  panel, every key goes to the menu unless a server's question is shown; its status is flashed;
  Enter's `/resume <id>` is recorded in the input history (the command center records it) and
  run through `App::command`; `App::command`: `/new|/clear|/resume|/continue` asks
  `resume_menu_command` first. USAGE: `[--resume [ID]]` and one line. `session_command` keeps
  its text list for bare `/resume` (what a caller without the menu gets; doc says so).

### Deviations (named in the module texts)
1. `/continue` alone opens the menu when the directory has two saved sessions or more (the
   original reopens the newest; with one it still does, with none its text).
2. `polybius chat --resume` without an id opens the menu at start over the new session's empty
   screen, without the answer row (the original refuses: `Option '--resume <value>' argument
   missing`).
3. No prompt count yet: `ScreenStore::load` writes (ledger settlement, compaction recovery) and
   the read-only `messages` reads every part of up to 50 sessions while the classification is
   lane t2's private `restore_items`. Request R-T3-RESUME-1 (lanes/t3/REQUESTS.md).
4. The current session's row: name, then `  current` (muted), the name cut to leave room.
5. Narrow screens: where the helper wraps, the prompt row is dropped instead of being drawn under
   the helper (the original's overdraw, frame E1).
- Kept as the original: the detail `shortId | directory  (time | root)` cut to 55% (at width 100
  the time is cut away, as in the original; the predecessor's idea of leading with the time was
  not ordered and is not built); the mode keys and Ctrl+C do nothing while the menu is open (the
  original's selection takes every key); no mouse.

### Tests
- zc-tui (43 passed, was 36): `app_selection_state::tests::a_selection_opens_with_an_empty_
  filter_and_a_clamped_row`; `app_selection_keyboard::tests::{the_keys_move_filter_choose_and_
  cancel_as_the_original (resume_menu_probe.ts P1 to P7), a_disabled_row_and_a_selection_
  without_filter, the_window_follows_the_selected_row}`; `app_selection_panel::tests::{the_rows_
  are_the_originals_at_content_width_94_and_54, the_budgets_follow_the_original, the_detail_
  joins_secondary_meta_and_the_disabled_note}`.
- polybius `chat::tests::the_session_options_resume_continue_and_the_save_switch` updated
  (`--resume` alone, `--resume --yolo`, `--resume -c`, `--resume --no-save`, USAGE).
- agent_loop `sessions::resume_menu` (9 tests; sessions saved by real turns of the scripted
  model in scratch directories, the box of the painted frame compared row by row with the
  probe's rows, generated from frames.txt by an awk program: box characters as `+ - |`, the
  directory's prefix as `#`; screens of 115 and 75 columns give the original's box widths 98 and
  58): `open_then_escape_leaves_the_conversation_as_it_was` (A1; one margin row, then the input
  box's top border; Esc: `Selection cancelled.`, items and session id unchanged),
  `down_twice_and_enter_reopen_the_third_of_five` (A3; `Selected gamma.` and `/resume
  sess_probe_03_gamma`; reopened gamma; menu again: A1 with `gamma  current`),
  `the_filter_narrows_and_backspace_widens` (B1, B2, B3 with `Selection filter cleared.`, B4,
  Enter `No matching item to select.`, Ctrl+C, Shift+Tab, Tab do nothing),
  `a_list_longer_than_five_rows_scrolls` (C1, C2, C3), `a_directory_without_sessions_opens_the_
  empty_menu` (D1), `a_narrow_screen_keeps_the_five_rows` (E1 but the clean helper line),
  `continue_alone_opens_the_menu_from_two_sessions_on` (two: menu; one: reopens alpha),
  `resume_with_an_id_reopens_as_before` (beta, `Session not found: sess_none`, unsaved run),
  `resume_without_a_value_opens_the_menu_at_start` (`open_screen` on a scratch home and store:
  A1, no answer row, Esc leaves the start screen). 5 repeated runs: 9 passed each, 0.76 to
  1.02 s.
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 152, agent_loop 106, approval
  38, bash_tool 20, file_tools 3, home_file 3, tools 3 = 325 passed, 0 failed, 0 ignored.
  `configured_start::without_configuration_the_screen_starts_as_before` unchanged and green.

### Not verified
- `App::key` / `App::command` routing on a real terminal (the tests drive the same functions
  the App calls; the App itself needs a terminal); the flashed status texts on the status row;
  colours (the frames are the painter's characters); a live run against the user's database.
- What the original does with paste while the menu is open (the port pastes into the input box,
  which stays visible); not probed.

### To see it live
`/resume` (or `polybius chat --resume`), then Down, Down, Enter; type part of a title to filter,
Backspace or Ctrl+U to widen, Esc to close; `/continue` in a directory with two saved sessions.

## BRIEF-24 (2026-12-02): Bash rows show their full output

Queue after it (coordinator, 2026-12-02): the `/resume` menu (second order of the user). Items A
(title request after the first turn) and B (first-request comparison) were WITHDRAWN by the
user before they were started: nothing of them exists.

### Step 1 DONE: the original pinned (`lanes/t3/bash_output_probe.ts`)
Run: `env -i HOME=$PWD/lanes/t3/scratch/bash-output-probe/home-<n> PATH=$PATH TERM=dumb ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t3/bash_output_probe.ts` (fresh HOME per run). The real
bootstrap app, scripted model, one call per step, TuiApp under the test renderer at 100 x 400;
frames in `lanes/t3/scratch/bash-output-probe/frames.txt`. Facts:
- MAIN transcript, live (A1 at 1,000 ms and A2 at 3,500 ms of a 4 s command, A3 at the end):
  NO output for any call. A row is `Tool Bash <status>` plus `  command: <command>` (background
  adds `  background: true`; TaskOutput: `  task_id: <id>`, `  block: true`, `  timeout:
  10000`). Running: `Tool Bash running`, nothing under it although two progress events arrived
  (payload `outputPreview {text, fullText, totalLines, totalBytes, linesEstimated}`, `stdoutTail`;
  `text` = last 5 lines, `fullText` = last 100 lines of a tail read of at most 4 KiB). A failing
  command (`exit 3`) is `Tool Bash completed` (a `tool_call_result`, not an error). Empty, 500
  lines, a 299-character line, background, TaskOutput: the same two-row shape.
- Result texts (`EV.tool_call_result.*`, the model's text): `one\ntwo\nthree`; `(Bash completed
  with no output)`; `Exit code 3\npartial\noops`; `1\n...\n500`; the long line whole; `r1\nr2\nr3`;
  background `Command running in background with ID: <task>. Output is being written to:
  <file>. You will be notified when it completes. To check interim output, use Read on that file
  path.`; TaskOutput `<retrieval_status>success</retrieval_status>\n\n<task_id>..</task_id>\n\n
  <task_type>local_bash</task_type>\n\n<status>completed</status>\n\n<exit_code>0</exit_code>\n\n
  <output>\nbg-start\n1\n...\n12\n</output>`; `seq 1 8000` (38 KB, over Bash's 30,000-character
  cap `BASH_MAX_OUTPUT_LENGTH`): `<persisted-output>\nOutput too large (38KB). Full output saved
  to: <file>\n\nPreview (first 2KB):\n1\n2...` (the uncut output lives in that file).
- REOPENED session (R1, `loadSessionTranscript` -> `initialResult.restoredMessages`): every
  completed tool part carries `output` = the saved model text and the row shows it: title `Bash`
  (muted), detail rows, `  output:`, then the first 8 lines (blank ones dropped after the cut),
  each cut to width - 4 with `...`, then `[truncated N lines]` (500 lines: 1 to 8 and
  `[truncated 492 lines]`; TaskOutput: its 4 non-blank lines of the first 8 and `[truncated 17
  lines]`). A failed part shows its error only.
- Child view (app-subagent-transcript.ts, read and pinned in BRIEF-19): a `tool_call_*` event's
  string `result.content` (else the stdout and stderr tails) becomes the row's output, the same
  8-line component.
- No fold or expand control anywhere: app-tool-components.tsx has no key, no click, no state.

### Step 2 and 4: built and tested
Before: a main Bash row showed `Tool Bash completed` and `command:` only; while a command ran
longer than 2 s the row showed the progress `text` (last 5 lines), which then stayed after the
result; a reopened row showed no output; the child view cut at 8 lines.
Now (the user's order; deviations named in the module texts):
- `zc_tui::app_tool_components`: `FULL_OUTPUT_TOOLS` = Bash, TaskOutput; `shows_full_output`,
  `screen_tool_part_rows` (the screen's renderer: those tools get `full_output_rows`, every other
  tool the original's `tool_transcript_part_rows` unchanged), `full_output_rows` (every line
  under the 4-column indent, wrapped by cluster at width - 4 with the indent on each
  continuation row, nothing cut or trimmed, blank lines inside kept, a final newline opens no
  row, tabs to stops of 4, control characters dropped by the grid's wrap; blank-only output: no
  rows).
- `chat_parts::PartList::apply`: the result of a COMPLETED Bash or TaskOutput row becomes its
  `output` (live, a child's transcript, and a reopen, which replays results through `apply`); a
  progress read arriving after the result is dropped; a FAILED row keeps its error row only.
- `chat_agent::progress_sink`: shows `outputPreview.fullText` (else `text`, else the tails); a
  read without text (TaskOutput's waiting progress) sends nothing.
- `chat_tool_view`: draws through `screen_tool_part_rows`.
- "Full" = the call's text as returned: Bash keeps at most 30,000 characters
  (`BASH_MAX_OUTPUT_LENGTH`, at most 150,000); above it the row shows the original's
  `<persisted-output>` text (path of the call's output file plus a 2 KB preview), the uncut
  output is in that file. While a command runs the screen receives only the progress reads
  (first after 2,000 ms, then every 1,000 ms, each the last 100 lines of at most 4 KiB): the row
  shows that window; the result replaces it.

Deviations: live main rows show output (original: none); every line (original: 8 and
`[truncated N lines]`, after a reopen and in the child view); wrapped (original: cut with
`...`); blank lines kept (original: dropped); no fold control (the original has none, so none
was added).

### Step 3: which other tools show their result today (unchanged in this brief)
Main transcript, live and reopened alike: Read (title `Read <path>` + range rows), Glob, Grep,
TodoWrite, TodoRead, Agent, AskUserQuestion, Skill, WebFetch, the memory tools and MCP tools
show their input rows only, NO result; Write and Edit show their result as the diff box (12
rows, `... diff truncated`). Child view: every tool with a non-empty result shows it under
`output:` with the original's 8-line cut. The original shows every completed tool's result (8
lines) after a reopen; the port shows none for those tools (open question for the user).

### Tests (BRIEF-24 DONE; file states: all `done`)
Files: zc-tui app_tool_components.rs, polybius chat_parts.rs, chat_agent.rs, chat_tool_view.rs,
tests/agent_loop.rs (each 0 diagnostics, clippy-mine 0 findings, fmt-mine clean, 0 non-ASCII).
- zc-tui `app_tool_components::tests`: `a_bash_row_on_the_screen_shows_every_line_of_its_output`
  (500 lines: original 2 + 1 + 9 rows ending `[truncated 492 lines]`; screen 503 rows; TaskOutput
  the same; Read unchanged), `full_output_rows_wrap_long_lines_and_keep_every_character`.
- polybius `chat_agent::tests::progress_shows_the_preview_text_else_the_tails` (fullText, text,
  tails, nothing for a text-less read).
- agent_loop `notices::bash_rows::a_bash_row_shows_every_line_of_its_output_live_and_after_a_reopen`
  (real turn loop, scripted model, saved session, the probe's nine calls plus `seq 1 8000`;
  progress every 50 ms after 100 ms in the test's adapter options): frame while `c_run` runs
  (`Tool Bash running`, `command:`, `output:`, `r1`, `r2`); every row of every call in order on
  the transcript (few, empty text, `Exit code 3` text, 500 lines, the 299-character line in 89-cell
  pieces, the `<persisted-output>` text with the uncut 8,000 lines in the named file, `r1 r2 r3`,
  the background text, the TaskOutput text with its blank lines), no `[truncated`; the end frame
  (`11`, `12`, `</output>`, `all done`); a frame scrolled to the middle (rows `250` to `259`,
  `all done` out of view); the same rows after `reopen_session` from the store, and its end frame.
  `notices::bash_rows::a_subagents_bash_row_shows_every_line_in_the_child_view` (foreground
  child runs `seq 1 20`; the child view shows all 20, no `[truncated`).
  Both repeated 5 times: 5 passed each, 1.76 to 1.78 s per run.
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 152, agent_loop 97, approval
  38, bash_tool 20, file_tools 3, home_file 3, tools 3 = 316 passed, 0 failed, 0 ignored;
  `./x test -p zc-tui`: 36 passed. `configured_start::without_configuration_the_screen_starts_
  as_before` unchanged and green.
- Not verified: the live screen on a real model; a terminal's own rendering of a 500-line row
  while it scrolls (the frames are the painter's grid); colour escape sequences in a command's
  output (ESC is dropped by the wrap, the rest of the sequence stays visible as text).
- To see it live: ask the model to run `seq 1 40`, `ls -la /`, and `for i in 1 2 3; do echo $i;
  sleep 2; done` (the rows show every line; the last one shows its lines while it runs).

## BRIEF-23 (2026-12-02): a configured session saved and reopened

Method (coordinator's order of the user, 2026-12-02): a part is written in one pass across its
files, then each file is compiled to zero diagnostics on its own, then clippy, fmt, tests.

### Part 1, step 1 DONE: the original pinned (`lanes/t3/resume_selection_probe.ts`)

Run: `env -i HOME=$PWD/lanes/t3/scratch/resume-selection/<case>-<n> PATH=$PATH TERM=dumb ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t3/resume_selection_probe.ts <case>` (fresh HOME per run,
the probe creates it; cases `switch`, `effort`, `gone`, `gone-default`). The CLI's own
`createTuiSubmitPrompt`, legacy user file with `local/m1` (default) and `main/p1`, levels
`disabled`, `enabled`, a stand-in on 127.0.0.1. Facts:
- A turn stores the user message with `modelSelection {providerId, modelId, options:
  {reasoningLevel}}` and `model {providerID, modelID, variant: <level>}`; the assistant message
  with `providerId`, `modelId`; `model_usage` with provider, model, variant = level.
- `/model main/p1$disabled` writes the `runtime/model_selection` entry and, at the start of the
  next turn, a `model_change` timeline row (assistant message, `finish` `completed`, part with
  `toModel`, `fromModelSelection`, `toModelSelection`, labels `provider/model`). `/effort`
  rewrites the entry, no timeline row.
- `/resume <id>` inside the program, default changed in between (`/model local/m1$enabled`):
  answer `model main/p1`, `thoughtLevel disabled`; `/model` -> `Current model: main/p1.` + list;
  `/effort` -> `disabled (current)`; the next turn goes to `/main/v1` with the `disabled`
  fields, 8192; the personal default stays `local/m1 enabled` (a resume saves nothing).
  `effort` case: the stored level wins the same way (`disabled` over the default `enabled`).
- `-c` / `--resume <id>` at start: `getSessionMetadata()` gives `model ""` and `/model` says
  `Current model: not selected.` until the first prompt (the original prepares the resume
  lazily); that prompt goes to the stored `main/p1 disabled`, after it the metadata is `main/p1`
  `disabled` and `/effort` lists `disabled (current)`.
- Stored selection no longer in the registry (`gone-default`: `main` removed from both provider
  files, the default `local/m1 enabled` valid): NO fallback to the default. `/model` ->
  `Current model: not selected.` + the list; `/effort` -> `Reasoning effort selection is not
  available for the current model.`; a prompt -> `Model creation failed`, no request, the prompt
  stored with `model {}` and no `modelSelection`. (`gone`: default gone too, same answers.)
- Source: bootstrap create-app.ts `restorePersistedModelSelection` (stored selection bound only
  when `registry.validateSelection` passes, else unbound), session-store.ts
  `readSessionModelSelection`, runtime-config.ts (`initialModelSelection` on resume).
Request R-T3-SEL-1 (lane t2) written: the store side (facts selection, rows, entry,
`set_selection`, the timeline row, `LoadedSession::selection`).
- `/new` after a resume (case `effort`, E8 to E10): the default for new sessions
  (`local/m1 enabled`), not the resumed session's `disabled`.

### Part 1, step 2 DONE (screen side; the store side waits for R-T3-SEL-1)
File states: chat_session.rs done, chat.rs done, tests/agent_loop.rs done (each 0 diagnostics,
clippy-mine 0 findings, fmt-mine clean, 0 non-ASCII bytes).
- chat_session.rs: `PendingSelection { New, Reopened(Option<ModelSelection>) }`;
  `ChatSession::selection` (the registry selection now), `default_selection` (the default for
  new sessions), `pending_selection` + accessors; `reset` sets `New`; a child gets its own empty
  ones.
- chat.rs: `session_selection(options)`, `registry_screen(config)` (start model
  `ScreenModel::Configured`), `routes_to_registry(name, options, config)` (the App's `/model`
  `/effort` `/variant` guard: `/model` also on an unbound registry screen), `bind_selection` /
  `unbind_selection` (refused endpoint + `chat.refusal` = `Model creation failed`, network
  kept), `loaded_selection(loaded)` (today's rows: `polybius-endpoint` + model id),
  `apply_pending_selection` (registry screen only: `New` -> default; `Reopened(stored)` ->
  stored when `registry_selection_endpoint` accepts it, else unbound; `Reopened(None)` ->
  unbound; stored `polybius-endpoint` -> default). Called in `open_screen` after the start
  reopen and in `App::command` after `/new` `/clear` `/resume` `/continue` `/rewind` `/fork`;
  `reopen_session` sets `Reopened(loaded_selection(..))`; `open_screen` sets the start
  selection and default; a saved `/model` or `/effort` sets the default; `/effort` updates the
  session's selection.
- Tests (agent_loop `configured_start::`): `a_reopened_session_goes_on_with_its_stored_
  selection_and_new_with_the_default` (probe B4 to B7, E8 to E10, A2/B1: `/model` and `/effort`
  texts through `routes_to_registry`, label `main/p1 (disabled)`, window 65536, the request to
  :8081 with model p1 and the 5 `disabled` fields + 8192, nothing written by the resume; `/new`
  -> enabled fields + 4096 on :8080; after a saved `/model main/p1$disabled` `/new` keeps it),
  `a_reopened_session_whose_selection_is_gone_stays_unbound` (H1, H2, H3: `not selected` list,
  no-levels text, `Model creation failed` with 0 requests; `/model local/m1` binds again; a
  `polybius-endpoint` row -> the default; the own endpoint unchanged, `/model` not routed).
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 152, agent_loop 94, approval
  38, bash_tool 20, file_tools 3, home_file 3, tools 3 = 313 passed, 0 failed, 0 ignored.
  `configured_start` 20 passed (the rule-above-all test unchanged and green).
- Deviations: the start reopen binds before the first frame (the original: lazily at the first
  prompt; its `/model` says `not selected` until then); a session stored on `polybius-endpoint`
  goes on with the default (the original would leave a non-registry selection unbound; every
  row the screen wrote so far says `polybius-endpoint`); the own endpoint reopens as before.
- Not done until R-T3-SEL-1 exists: `facts` filling the selection, `/model` and `/effort`
  writing it (`set_selection`), the timeline row, `loaded_selection` reading
  `LoadedSession::selection`; an end-to-end test through the real store (`-c` / `--resume` /
  `/resume` of a session saved after a configured `/model`). Not tested: `Reopened(None)`
  (source-read: unbound) and a stored selection without a level (source-read: unbound).

### Part 2 DONE: the three missing tests (STOP: report)
Pinned first (probe case `agents`: parent on `local/m1`, profiles `local-nope` and `on-local`
with `thoughtLevel: disabled`; run line above with `agents`):
- R1 refused selection: Agent result `Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728} Model:
  local/nope`, `readSubagents` = `{childSessionIds: [], running: [], ended: {total: 0}}` (the
  sidebar's directory: NO row), no child session row in the database.
- R2 background `on-local`: launch answer `Async agent launched successfully. ...`; the child's
  request (the only one offered RespondToCoordinator, 14 tools) to `/local/v1`, streamed, model
  m1, `thinking disabled`, `enable_thinking false`, `reasoning_effort none`, `reasoning none`,
  4096; parent requests `enabled`; the ended row `status: success`, summary `child done`.
  Unexplained: one more request before the child's (`req4`: 17 tools, NOT streamed, the
  `disabled` fields); not identified, the screen makes no such request.
Built: chat_subagent.rs `run_profile` checks `child_target` first: a refused selection returns
`PortError::named("CoreError", text)` (the failed path's error, same Agent result) before any
registry task, `Started` row or child session (was: a `Failed` row). Foreground only: a
background child with a refused selection is not pinned and still gets a Failed row.
Tests (file states: chat_subagent.rs done, tests/agent_loop.rs done):
- dispatch of `/model` and `/effort`: `routes_to_registry` (the App's guard) through the test
  helper `dispatch` in both part 1 tests (configured model, unbound registry screen, own
  endpoint `/model` false, `/effort` and `/variant` true, `/system` false).
- `configured_start::a_refused_child_has_no_row_and_a_background_child_runs_on_its_provider`:
  R1 (2 requests, the text, `chat.subagents` empty after every event applied), R2 (3 requests,
  exactly 1 child request: :8080, the disabled fields + 4096; both parent requests the enabled
  fields + 4096; one row `on-local` ended `Completed`; waits up to 10 s for the end, then
  `shut_down` joins the child). Repeated 5 times: 5 passed, 0.52 to 0.54 s each.
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 152, agent_loop 95, approval
  38, bash_tool 20, file_tools 3, home_file 3, tools 3 = 314 passed, 0 failed, 0 ignored;
  `configured_start` 21 passed. clippy-mine 0 findings; fmt-mine clean; 0 non-ASCII bytes in
  chat.rs, chat_session.rs, chat_subagent.rs, agent_loop.rs, the probe. (A first test run met
  17 errors in lane t5's zc-core runtime files mid-edit; the retry a minute later compiled.)
- Not verified: the App's own key loop typing `/model` (the guard is tested, `App::command`
  needs a terminal); the live screen.

### Part 3: nothing to do yet
`ScreenConfig::provider_label` does not exist (grep of chat_config.rs, 2026-12-02); the list
keeps the provider id (R-T3-CFG-4 open).

## BRIEF-22 (2026-12-02): the configuration on the screen, part 3

### Step 0 DONE: the sidebar's `instructions` line names every file that is sent

- chat.rs `sent_instruction_files(chat, home_path, session, home) -> Vec<InstructionFile>`: the
  original's files `turn_instructions` adds after the home file (same dedupe by resolved path),
  without a source the request renders as nothing (body trims to empty, zc-core
  `build_instruction_source_content`). Label: relative to the start directory when the file is
  there and that directory is not the home, `~/<rel>` under the home, else the whole path.
  Computed in `open_screen` (the first frame) and in every `App::draw` (`/system` can change
  the home file).
- chat_view.rs `Ui::instruction_files`, `InstructionFile { label, chars }`,
  `instructions_value(files, width)`: one file `<name>, <size> chars` (as before); several:
  names and size, else names, else `<n> files, <size> chars` (value width 27). Under a custom
  system prompt the `system` line stays and the original's files get their own `instructions`
  line (none without them: frames without configuration unchanged).
- Tests: agent_loop `configured_start::the_sidebar_names_every_instruction_file_that_is_sent`
  (5 machines on the frame: `3 files, 39 chars` (home file held trimmed: 10 + 14 + 15),
  `~/CLAUDE.md, AGENTS.md`, blank file not named `AGENTS.md, 6 chars`, `--system` ->
  `system Be brief.` + `instructions AGENTS.md, 15 chars`, nothing -> `none` and no second
  line); chat_view `the_instructions_value_falls_back_from_names_and_size_to_names_to_a_count`.
  `configured_start` 13 passed (the rule-above-all test unchanged and green); chat_view 17
  passed; clippy-mine 0 findings; 0 non-ASCII bytes in chat.rs, chat_view.rs, agent_loop.rs.
- Not changed: the empty screen's `instructions: <home>, N characters` line and `--check`'s
  line still name the home file only (the brief names the sidebar line).

### Part 3, R-CFG-12 DONE: profiles and subagents on a configured provider

Pinned on the ORIGINAL command line program (`lanes/t3/subagent_provider_probe.ts`: `zcode
--prompt "Use <type>."` per profile, scratch HOME, two openai-compatible providers of the legacy
user file on a scripted stand-in on 127.0.0.1: `main/p1` the parent, `local/m1`+`m2` the llama
example; run `env -i HOME=$PWD/lanes/t3/scratch/subagent-provider/home2 PATH=$PATH TERM=dumb ./x js
lanes/t3/subagent_provider_probe.ts`, printout on stdout, 8 cases):
- The CLI passes NO selection resolver (`resolveEffectiveModelSelection` is set only by the
  protocol entrypoint, bootstrap/src/zcode-protocol-entrypoint.ts:249), so the request's
  `Cannot start subagent: ... [reason=model-not-found; ...]` is NOT what the original says. Its
  model factory checks the selection (`registry.validateSelection` +
  `createRegistrySelectionProtocolError`, bootstrap/src/app/provider-registry-selection.ts) and
  the Agent tool result is the bare text:
  `local/nope` -> `Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728} Model: local/nope`;
  `nowhere/none` -> `Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728} Provider: nowhere`;
  `local/m1` without thoughtLevel -> `Reasoning level is required for local/m1`;
  `thoughtLevel: turbo` -> `Reasoning effort "turbo" is not supported by local/m1`;
  `local/m2` + `high` -> `Reasoning effort "high" is not supported by local/m2` (the llama
  levels are `disabled`, `enabled`). No child request in any of them.
- `local/m1` + `disabled`: the child's request goes to `/local/v1/chat/completions`, model `m1`,
  body `model, tool_choice, stream, stream_options, thinking:{type:disabled},
  enable_thinking:false, reasoning_effort:"none", reasoning:{effort:"none"},
  max_completion_tokens:4096`; the parent stays on `main/p1` (level enabled -> `high` fields,
  8192). No model, or a bare `model: m2` (no `provider/` -> no selection): the child inherits
  `main/p1` with the parent's fields.
Built:
- chat_session.rs `ChatSession::config: Option<Arc<ScreenConfig>>` + `with_config` (a child
  inherits it; `None` for every `ChatSession::new`); chat.rs `open_screen` sets it;
  `agent_storage_root(config) = config.storage_dir()` replaces `default_agent_storage_root()` in
  `run`.
- chat_subagent.rs `child_target` (replaces `child_model`): `resolve_subagent_selection` without
  resolver as the CLI; no concrete model -> the parent's endpoint/model/live stats; registry
  without providers -> the profile's model id on the screen's endpoint (as before); else
  `registry_selection_endpoint(config, selection)`: provider, model, then
  `zc_provider::registry::validate_model_selection_options(levels of endpoint_for, selection)`,
  each refusal mapped to the original's text; `polybius/<id>` = the screen's own endpoint when no
  registry provider has that id; an API type other than chat completions -> `<provider>: <type>
  is not spoken by this screen yet`. OK -> `Endpoint::configured(..)` + the parent's network,
  live stats off; refusal -> `Endpoint::refused(text)` (the child's turn fails before any
  request, the task ends Failed, the Agent result is the text).
Tests (agent_loop `configured_start::`): `a_profiles_provider_model_runs_its_child_on_that_
providers_endpoint` (llama example + `--base-url http://127.0.0.1:9/v1 --model p9`: child URL
`http://127.0.0.1:8080/v1/chat/completions`, `Bearer any-non-empty-text`, model m1, the 5 tail
fields of `disabled`, parent on :9; the 4 refusal texts with 2 requests each and none to the
child; `inherit` and `model-only` on :9 with p9; no configuration -> m1 on :9 without fields;
only the user file and the 7 profiles under the home), `the_profiles_storage_root_is_the_
configurations_storage_dir` (`~/.zcodium`, a user file's `storage.dir`, `ZCODE_STORAGE_DIR`).
Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 150 passed + 1 FAILED (lane t4's
`chat_config::tests::a_load_without_home_reads_nothing_under_a_home`, chat_config.rs:3009, file
being rewritten by lane t4 at the time; untouched by lane t3), agent_loop 89, approval 38,
bash_tool 20, file_tools 3, home_file 3, tools 3. clippy-mine 0 findings.
Deviations: the request's `Cannot start subagent: ...` texts are not used (the original CLI
does not produce them, see above); the API-type refusal of a child is the screen's own text; the
selection check reads the levels through `endpoint_for` (`optionSpecs.reasoningLevel.values`,
the same list `validateSelection` reads).
Not verified: a background profile on a configured provider (same `run_child` path, no test);
the original's sidebar row of a refused child (not probed: the port shows it Failed).

### R-CFG-19 and R-CFG-22 DONE (coordinator's note during part 3)

- R-CFG-19: `endpoint_network` applies `modelStream.idleTimeoutMs` when
  `config.model_stream_idle_timeout_set()` (no comparison with 600,000 any more; the unused
  `DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS` import removed). Test `configured_start::a_stated_
  default_idle_limit_is_applied_and_the_default_is_not`: user file 600000 -> `Some(600000)`; no
  file -> `None`; user 600000 + project `zcode.json` `{"modelStream":{}}` -> `None`.
- R-CFG-22: chat.rs `load_screen_config(options, home: Option<&str>, cwd, env)`: `None` ->
  `ScreenConfig::load_without_home`; `run` uses it; `agent_storage_root` now returns
  `Option<PathBuf>` from `try_storage_dir()` (`None` for a `~/` root without a home). Test
  `configured_start::a_start_without_a_home_reads_no_user_file_and_says_why`: a llama user file
  in the scratch home is not read (own endpoint, build default URL), `home_dir() None`, the
  notice holding `NO_HOME_FAILURE` is a dim row of `open_screen`, no storage root, nothing
  written. `run` itself has no test (it opens the terminal).
- `configured_start` 17 passed; clippy-mine 0 findings; 0 non-ASCII bytes in chat.rs,
  chat_subagent.rs, chat_session.rs, agent_loop.rs.

### Part 3, R-CFG-13 DONE: `/model` and `/effort` for a configured session (STOP: report)

Built (chat.rs unless named):
- `ModelOption { provider_id, model_id, provider_label, levels }` (+ `reference()`,
  `default_level()` = last level), `model_options(config)` (registry order, levels through
  `endpoint_for`), `on_configured_model(options)` (provider not `polybius`, not refused),
  `selection_label(options)` (`provider/model (level)`), `resolve_model_selection(arg, catalog)`
  (`resolveTuiModelSelection`: exact `provider/model`, else `zc_shared::model_selection::
  parse_model_picker_value`; level requested or catalog default; checked), `configured_model_
  command(name, arg, &mut options, &mut chat, &session, &config)`: the original's answers; a
  switch sets `Endpoint::configured(endpoint_for(..))` with the old `network`, `options.model`,
  `chat.model` + the model's window (`NetEvent::Models`), `session.set_server_context_window`,
  `session.record_model`, then `remember_selection` (`save_default_selection`; failure ->
  `selection_save_warning`). Dispatch: `/model` on a configured model, `/effort` and `/variant`
  always (own endpoint: `Reasoning effort selection is not available for the current model.`);
  the own endpoint's `/model` unchanged.
- chat_view.rs: `Ui::selection` (set in `open_screen` and every `draw`) replaces the model id in
  the sidebar's `model` row and the input box footer; `/effort` added to COMMANDS (23 entries,
  after `/locale`, so the panel order tests stand).
Tests: agent_loop `configured_start::model_and_effort_switch_a_configured_session_and_save_the_
selection`: nothing written at start; the 12 llama answers byte for byte; after each the personal
file (absent before the first save; 1202 bytes `disabled` / 1201 `enabled`, no final newline,
mode 600, content = the probe's); frame rows `model        local/m1 (disabled)` and footer
`local/m1 (disabled) 127.0.0.1:8080`; the next turn to :8080 with the `disabled` fields; case two
(cross-provider switch: base URL and window follow, saved `main/p1` `disabled`, next turn to
:8081; the list line of the named provider is not asserted, R-T3-CFG-4); broken personal file
(both answers carry `JSON Parse error: Expected '}'`, file unchanged, the selection still
switched); own endpoint (no label, `/effort` text, nothing written).
Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`, final): lib 151, agent_loop 92,
approval 38, bash_tool 20, file_tools 3, home_file 3, tools 3 = 310 passed, 0 failed, 0 ignored.
`./x test -p zc-adapters context`: 1 passed. `./x mine -p polybius`: 0 errors, 0 warnings;
clippy-mine 0 findings; 0 non-ASCII bytes in chat.rs, chat_view.rs, chat_subagent.rs,
chat_session.rs, agent_loop.rs and both probes.
Deviations: nothing written at start (see below); provider label = id (R-T3-CFG-4); a model of
another API format is refused with the screen's text; the original's answer fields `modelOptions`,
`effortOptions` (picker data of its TUI) have no consumer on this screen.
Not verified: the live screen (rule: no live model); `/model` typed into the running App (the
dispatch line is not under test, `configured_model_command` is); a `--resume` of a session after
a configured `/model` (record_model stores the model id only).

Pinned on the ORIGINAL (`lanes/t3/model_command_probe.ts`: the CLI's own `createTuiSubmitPrompt`
with `prepareCliProviderRuntimeEnv` as main.ts calls it, one fresh scratch HOME per case:
`env -i HOME=$PWD/lanes/t3/scratch/model-command/<case>-<n> PATH=$PATH TERM=dumb ./x js --preload
./lanes/t3/sea_stub.ts lanes/t3/model_command_probe.ts <case>`, cases llama, two, broken-save):
- list: `Current model: local/m1.\nAvailable models:\n- local/m1 (m1; local)\nUse /model
  <provider/model> to select a model, then /effort <level> to change reasoning effort.`; label =
  model id always, provider label = `providerName ?? providerId` (`two`: `- main/p1 (p1; Main
  server)`; source `toModelOption`, bootstrap/src/app/provider-registry-selection.ts:184),
  `defaultLevel` = the last published level.
- `/model local/m1` -> `Model switched to local/m1 (enabled).` (catalog default level, not the
  current one); `local/m1$disabled` -> `(disabled)`; `local/nope` -> `Unable to switch model:
  Model is not available: local/nope`; `nope` -> `Unable to switch model: \u{6a21}\u{578b}
  \u{9009}\u{62e9}\u{7f3a}\u{5c11} Provider: nope`; `local/m1$turbo` -> `Unable to switch model:
  Select a supported reasoning effort: disabled, enabled`; arguments trimmed.
- `/effort` and `/effort list`: `Current reasoning effort: enabled.\nAvailable reasoning
  efforts:\n- disabled\n- enabled (current)\nUse /effort <level>, /variant <level>, or /effort
  list.`; `/effort DISABLED` -> `Reasoning effort switched to disabled.` (case-insensitive);
  `/effort turbo` -> `Unable to switch reasoning effort: Unsupported reasoning effort: turbo.
  Available efforts: disabled, enabled.`
- Saves: every successful switch saves `{providerId, modelId, options:{reasoningLevel}}`; the
  personal file after `/effort DISABLED` is 1202 bytes, after `enabled` 1201 (mode 600). A
  broken personal file: the switch stands, the answer gains `\nWarning: The current selection
  is active, but could not be saved as the default for new sessions: JSON Parse error: Expected
  '}'` and the file stays as it is.
- DEVIATION forced by the rules: the original writes the personal file (1137 bytes, the legacy
  import, `defaultModelSelection` without options) when its app starts, before any command; the
  screen writes nothing at start, so its first save writes import + selection in one go.

## BRIEF-21 (2026-12-02): the configuration on the screen, parts 2 and 3

### Part 2 DONE (R-CFG-8, R-CFG-9, R-CFG-10, R-CFG-11) plus lane t2's three requests

Pinned on the original (probes in `lanes/t3/`, scratch HOME only):
- `config_screen_probe.ts` part F (real bootstrap app, scripted model, a user file per case):
  `features.subagent:false` drops Agent and SendMessage (28 -> 26 tools); `features.skill:false`
  and `skills.enabled:false` drop Skill and the skill listing; `features.compact:false,
  rewind:false` change NOTHING (28 tools, 1 checkpoint after a Write, `/compact` answers
  `Compacted`): the original reads both keys and has no consumer (grep: only the config adapter).
  R-CFG-8 asked for `/compact`, `/rewind`, `/fork` off; the original wins, so the screen does not
  read them.
- part I (`createNodeContextSourceAdapter`): `$HOME/.zcodium/AGENTS.md` (scope user, NOT
  `<storage.dir>`), then the first `AGENTS.md` from the cwd up to the git root (scope workspace;
  no git root: up to `/`), deduped by resolved path, read up to 100 KiB, merged (primary = the
  workspace file); a blank file is read but rendered as nothing; `CLAUDE.md` is not read; a
  directory named AGENTS.md is skipped. 8 cases.
- part L (`handlers/locale.ts` against the real app): 34 answers (status, list, unsupported,
  switched, `auto` -> `Locale set to auto; effective locale is <x>.`, `Config: <path>`, broken
  file -> `Unable to switch locale: Unable to parse config file as JSON: <path>`); `auto` at start
  is the detected locale (LANG=zh_CN.UTF-8 -> zh-CN), contrary to my reading of session-facade.ts.
- `stream_idle_probe.ts` (original CLI against a stalling stand-in on 127.0.0.1): the original
  RETRIES a stalled stream (requests at 1104, 3646, 36932, 104181 ms; idle window +30 s per retry,
  10 retries by default; still running at 150 s). With `ZCODE_MODEL_RETRY_MAX_RETRIES=0`: one
  request, exit at 2153 ms (1000 ms window) and 2649 ms (1500 ms); the turn's stored error
  (session db, model_usage) is `Model stream stalled: no event received for 1000ms.`.

Built:
- chat_session.rs: `SessionFeatures { subagent, skill }` (default both true), `with_features`,
  `instruction_files` + `with_instruction_files`, `with_web_fetch_network(&NetworkRuntimeConfig)`
  (WebFetch client: timeout, proxy, no-proxy, CA file). A child inherits features and files.
  `McpLaunch` always holds a configuration; `start_mcp` and `McpLaunch::new` REMOVED (lane t2's
  request 3: no caller of `McpServers::load` remains in lane t3's files); the first start uses
  the loaded value, every later start (`/new`, `/resume`) loads the files again (fixes a gap the
  moved test exposed: a declaration changed after start was not seen on `/new`).
- chat_tools.rs `available`: Agent and SendMessage only with `features.subagent`, Skill only with
  `features.skill`.
- chat_client.rs: `Endpoint::network: EndpointNetwork { idle_timeout_ms, http_proxy, no_proxy,
  ca_certificates }`, `client_options(streamed)`, `stalled_text()`; `StallWatch` (a transport
  that notes a zc_net Headers/Body timeout).
- chat_agent.rs: turn, title and WebFetch-model clients from `endpoint.network`; `run_step` maps a
  stall to the original's text; R-T2-CMP-1: the compaction job's `max_output =
  sampling.max_tokens.or(endpoint.max_output_tokens)`.
- zc-adapters `context/index.rs` (lane t3's skeleton): `resolve_user_instructions`,
  `merge_instruction_sources`, `find_project_root`, `resolve` (the instruction-file part of
  adapters/src/context/index.ts; env facts and project detection not ported, named in its text).
- chat.rs: `turn_instructions(chat, home_path, session)` (home file first, then the original's
  files, dedupe by path, `merge_instruction_sources`); `session_features`, `instruction_files`,
  `endpoint_network` (idle limit only when not the default 600,000: R-T3-CFG-2; CA file unreadable
  or no certificate -> notice `config: network.caCertFile <path> is not used: <error>`);
  `TypedOptions { theme, detected_locale }`; `ui.theme` when `--theme` not typed (auto = dark);
  `detect_locale`, `effective_locale`, `locale_notice` (`config: the UI locale is <x>; this
  screen is shown in English only`), `locale_command` (`/locale`, alias `/language`, saves with
  `config.save_locale`); `ScreenStart { config, locale }`; R-T2-HOME-1: `run` takes the home from
  `zc_libs::fsx::home_dir()` (HOME, else passwd) for the configuration and the screen inputs.
- chat_view.rs: `/locale` in COMMANDS (22 entries).

Tests (agent_loop.rs `configured_start::`, scratch homes; all expected values from the probes):
`the_feature_switches_offer_the_tools_the_original_offers` (5 cases, the request's tools and
listing with a scratch skill port), `the_original_instruction_files_follow_the_home_file` (home
CLAUDE.md + `.zcodium/AGENTS.md` + workspace AGENTS.md in the request; the blank case),
`the_instruction_lookup_finds_what_the_original_finds` (the 8 probe cases line for line),
`a_configured_idle_limit_ends_a_stalled_stream_with_the_originals_text` (stand-in thread on
127.0.0.1, `Failed("Model stream stalled: no event received for 1000ms.")` within 0.95..10 s,
the server thread joined with 1 request; no file -> `EndpointNetwork::default()`; proxy and the
CA notice), `the_theme_and_the_locale_come_from_the_files_and_locale_saves` (theme 3 cases, locale
cases zh, auto-lang-zh, none (40-byte file), broken, detection order),
`a_configured_models_summary_budget_is_its_declared_maximum` (R-T2-CMP-1: 4096 declared, 1500
typed). approval.rs MCP helper `start` now loads a ScreenConfig and calls `start_mcp_from`.
`without_configuration_the_screen_starts_as_before` unchanged and green.
Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 146, agent_loop 86, approval 38,
bash_tool 20, file_tools 3, home_file 3, tools 3 = 299 passed, 0 failed, 0 ignored.
`./x test -p zc-adapters context`: 1 passed. `clippy-mine` polybius and zc-adapters: 0 findings;
`fmt-mine` run; 0 non-ASCII bytes in the 9 touched Rust files.

Deviations (with reason):
- `features.compact` / `features.rewind` not read (the original has no consumer; probe F).
- No retry of a stalled stream (the screen never retries a model request); the text is the
  original's final one. The idle limit counts bytes (zc_net), the original counts stream events
  (an SSE comment keeps the screen's stream alive, not the original's). The default 600,000 ms is
  not applied (rule above all); a file stating exactly 600,000 is not told apart (R-T3-CFG-2).
- Model requests use only the configuration's proxy (`network.*`, `ZCODE_HTTP_PROXY`), not the
  generic HTTP_PROXY variables the original's `createNetworkProxyFetch` also reads (a machine
  without configuration must reach its server as before).
- `toolConcurrency.maxConcurrency` is not used: the screen runs every tool call as its own group
  (chat_tools.rs module text), so the setting cannot change anything; concurrent scheduling is not
  ported (NOT DONE).
- `network.timeout` reaches WebFetch only, as in the original (not the model requests).
- `/locale` writes the user file even when a project file declares `ui.locale` (R-T3-CFG-3);
  locale detection reads the environment only (no `Intl` locale); the screen stays English.
- The original's instruction files are sent with a custom system prompt (`--system`) and with
  `--no-home-file`, as the original builds its user context either way; those switches still
  govern only the screen's home file. Read failures of AGENTS.md are silent (the original logs).
- R-T2-HOME-1 has no test (it is `run`, which opens the terminal).

Not verified: the live screen; a proxy or CA file on the wire (no proxy or TLS stand-in); that
the summary-budget test failed before R-T2-CMP-1 (no revert was run); the original's
`ZCODE_MODEL_RETRY_MAX_RETRIES=1` turn text (the run ended at 35,049 ms with the print mode's
generic `Turn execution failed`).

### Part 3 NOT STARTED (stopped after part 2 on context); resume plan

- R-CFG-12: `run` passes `agent_storage_root: Some(PathBuf::from(config.storage_dir()))` instead
  of `default_agent_storage_root()` (test: `ZCODE_STORAGE_DIR` / `storage.dir` in a scratch file
  moves the profiles' root). In `chat_subagent.rs` find where a profile's `model` is resolved
  (`child_model`, line ~1792, and `resolve_subagent_selection`); give it
  `Some(&|s| config.resolve_selection(s))` with the parent selection `config.session_selection()`,
  and run the child on `Endpoint::configured(&config.endpoint_for(&selection)?)` (+ the parent's
  `network`). The session needs the config: add `ChatSession::with_config(Arc<ScreenConfig>)` or
  pass it through `SubagentHost`. Probe first: lanes/t3/profile_probe.ts already has `bad-model`
  (`model: nowhere/none`); pin `local/nope` -> `Cannot start subagent: Model unavailable /
  <Chinese text as \u escapes> [reason=model-not-found; selection=local/nope]` and a `local/m1`
  + `thoughtLevel: disabled` child's request body (reasoning fields of the disabled level).
  Test: llama example + `--base-url http://127.0.0.1:9/v1`, a profile `model: local/m1` ->
  the child's request URL `http://127.0.0.1:8080/v1/chat/completions`, model `m1`.
- R-CFG-13: probe `cli/src/command-center/handlers/model.ts` (112 lines) and `effort.ts` (91)
  with deps over a real app of a scratch home (as part L of config_screen_probe.ts) to pin every
  answer (list, switch, unknown model, unsupported level, `rememberCurrentModelSelection`'s
  warning). The screen's `/model` exists today (COMMANDS: `show the models, or switch: /model
  <id>`): for a configured start, list `config.registry_models()` with
  `endpoint_for(..).reasoning.levels`, switch `options.endpoint` to `Endpoint::configured(..)`
  (keep `network`), save with `config.save_default_selection(Some(&ModelSelection{..}))`, append
  `chat_config::selection_save_warning(..)` on error; `/effort <level>` checks
  `reasoning.levels`. Decide (and write here) that the screen's own endpoint (`polybius/<id>`) is
  never saved. A sidebar line or notice names the active model and level after the command.

## BRIEF-20 (2026-12-01): the screen starts from the loaded configuration

### Part 1 DONE (R-CFG-5, R-CFG-6, R-CFG-7, the memory switch, R-T2-CFG-2); STOP: context

Built (chat.rs unless named):
- `run` loads `ScreenConfig::load(&screen_config_inputs(&options, home, cwd, env))` first.
  `ChatOptions::typed: TypedOptions { base_url, model, env_mode, mode }` (parse_args keeps what
  was typed). `--yolo` is NOT given as a mode (decision: it is the screen's switch; as `--mode
  guarded` it would drop the files' `permission` object by the replacement quirk and make the
  mode the switch returns to guarded).
- `open_screen(options, ScreenInputs { config, home, working_directory, start_memory, skills,
  agent_storage_root, mcp }, StartStore, &tx) -> ScreenStart { options, chat, session, ui,
  home_path, list_models }`: the old body of `App::new` with the machine's parts injected (tests
  pass scratch ones); `App::new` only takes the result. `turn_spec(..)` builds every screen
  turn's spec (launch, `/compact`).
- `configure_options(&mut options, &config) -> ConfiguredModel::{Own, Configured(ModelInfo),
  Refused { notice }}`: start mode = `config.permission_mode()` (`apply_start_mode` unchanged:
  `--mode`/`POLYBIUS_MODE`/`--yolo` > stored project mode > files); Override/Default -> the
  screen's own endpoint exactly as parse_args made it; Configured (chat completions) ->
  `Endpoint::configured(e)` + model id, the model applied as the one listed model (window =
  declared `contextWindow`, `llama_cpp` false), no `GET /models`; another API type or
  `Unusable` -> `Endpoint::refused("Model creation failed")`, `chat.refusal`, notice
  `<provider>: <api type> is not spoken by this screen yet` for the API type.
- chat_client.rs `Endpoint` gained `provider_id`, `headers`, `reasoning`, `max_output_tokens`,
  `refusal`; `lists_models()`, `provider_headers()`, `option_map_fetch(fetch, budget)` (the
  original's `createModelOptionMapFetch`: the JSON body patched by the model's option maps).
- chat_agent.rs: every provider gets the declared headers (turn steps, WebFetch's model, titles);
  `run_step` wraps the transport with the option maps and the step budget
  `step_max_output_tokens` (`--max-tokens`, else the declared max, else 32,000, capped by
  window - count - 1,000 when positive: `resolveModelStepMaxOutputTokens`, count =
  `chat_compact::context_tokens`); `turn_loop` fails at once with `endpoint.refusal`.
- R-CFG-6: `config.notices()` then the screen's own notices (API type, memory) as dim rows before
  the agent profile notices; after a `--resume` reopen they follow the reopen's rows.
- R-CFG-7: `ChatSession::with_permission_config(permission_config(&config))`.
- Memory: off with `config.memory_off_notice()` when a file says false (the starter is never
  called); `--no-memory` / `POLYBIUS_MEMORY=off` as before.
- R-T2-CFG-2: `ChatSession::start_mcp_from(Arc<ScreenConfig>, env)` (`McpLaunch::from_config`:
  `McpServers::from_config`; no notices for the configuration's own directory because they are
  among `config.notices()`; another directory loads its own configuration and shows its MCP
  diagnostics as before); `open_start_store` uses `chat_store::configured_session_db_path(
  &config, home_known)`. `start_mcp(home, env)` stays for approval.rs's MCP tests.
- chat_state.rs `Conversation::refusal`; chat_view.rs: subtitle `no model: the configuration
  names none this screen can run`, status `no model` (error colour) while refused.
- approval.rs: the `#[ignore]` of `mcp::a_call_that_outlives_its_timeout_reads_the_executors_text`
  removed (R-MCP-1 closed by lane t2).

Tests (agent_loop.rs `configured_start::`, scratch home + workspace with `.git`):
- `without_configuration_the_screen_starts_as_before` (the rule above all): plain, `--base-url
  .../v1/ --model m2`, variables (`POLYBIUS_BASE_URL`, `POLYBIUS_API_KEY`, `POLYBIUS_MODE=plan`):
  URL, header list, body fields besides messages/tools, body length + FNV-1a 64 (44,590
  `5060..7ae5`, 44,542 `3df9..baae`, 48,143 `3d0b..a7c0`), first frame 130x34 FNV (`e13e..2091`,
  `f2ef..da02`, `b0eb..f02b`), window (None, 200,000), list_models true, nothing written under the
  home. The pins were printed by this same test on the refactored screen BEFORE it read the
  configuration (two runs, identical) and pass unchanged after.
- `the_llama_example_runs_on_its_configured_endpoint`: endpoint `http://127.0.0.1:8080/v1`, key,
  provider `local`, budget 4096, model m1, no list request, window 32768; request headers
  exactly authorization, content-type, user-agent; body tail = the original's (STATUS t4 2c)
  `thinking`, `enable_thinking`, `reasoning_effort`, `reasoning`, `max_completion_tokens` 4096 in
  that order; only the user file under the home; `--base-url http://127.0.0.1:9/v1` -> that
  endpoint, model None, list asked.
- `a_configuration_that_cannot_run_refuses_every_turn`: no key -> dim notice rows naming
  `providers.local.access.apiKey`, `Model creation failed`, 0 requests; `kind: openai` ->
  `local: openai-responses is not spoken by this screen yet`, same refusal.
- `the_configurations_notices_are_dim_rows_at_start`: the two broken-file rows (t4's pinned
  texts), mode build.
- `the_permission_defaults_come_from_the_files`: plan + `rule.disallowedTools` / `Tool Bash is
  explicitly disallowed`; `--mode edit` -> edit, not disallowed; with a scratch store: files plan,
  `/mode build` stored -> next start build, `--mode edit` -> edit.
- `the_memory_is_off_only_when_a_file_says_false`: starter not called, notice `config:
  features.memory is false, so the built-in memory is off`, no memory tool; `{"memory":{}}` ->
  starter called, no notice.
Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 143, agent_loop 80, approval 38,
bash_tool 20, file_tools 3, home_file 3, tools 3 = 290 passed, 0 failed, 0 ignored.
`clippy-mine -p polybius` 0 findings, `fmt-mine` clean, 0 non-ASCII bytes in the 8 touched files.

Deviations (module text of chat.rs): a configured provider is never asked for its model list and
gets no llama.cpp statistics fields (the original sends none); `--yolo` is no configuration layer;
the refused screen's subtitle/status are the screen's own texts and `/compact` answers `Model
creation failed`; `--check` with a refusal exits with `Model creation failed: <notices>`; the
auxiliary requests (WebFetch's model, titles) send the declared headers but no option-map fields
(the original applies the lowest level of `auxiliaryModelOptions`: not ported); the compaction
summary request (chat_compact.rs, not lane t3's) sends neither (REQUESTS R-T3-CFG-1).

Not verified: a declared `api.headers` reaching the wire (no pinned personal file with headers;
the code path is `Endpoint::configured` -> `provider_headers`); a step whose budget is capped by
the window (no test fills the window); the live screen (not started, rule: no live model);
whether the user's real home has the original's files: if `~/.zcodium/cli/config.json` declares
`provider`/`model` keys or a personal provider file exists, `polybius chat` without options now
starts on that configured model instead of the build's default URL (answer 4 of
`lanes/t4/BRIEF-2.md`, as built by lane t4); I may not read that home, so the coordinator must
check it before installing.

### Part 2 NOT STARTED; resume plan

- R-CFG-8: `config.config().features` in `open_screen`/`ChatTools`: `subagent: false` drops
  Agent, `skill: false` drops Skill (`ChatTools::retain` or a session flag read by
  `ChatTools::new`), `compact: false` -> no automatic/manual compaction (`/compact` answer),
  `rewind: false` -> no checkpoints, `/rewind` `/fork` off. One test per switch.
- R-CFG-9: idle timeout = `modelStream.idleTimeoutMs` on the turn's `ClientOptions::idle_timeout`
  (today None, chat_agent `turn_loop`), `network.timeout` total, proxy/CA, tool concurrency;
  pin the original's idle-timeout error text with a probe; stand-in server on 127.0.0.1.
- R-CFG-10: theme from `ui.theme` when `--theme` absent (ChatOptions needs `typed.theme`),
  `/locale <tag>` via `config.save_locale` (ScreenStart must keep `Arc<ScreenConfig>`).
- R-CFG-11: probe the original's user-instructions loader, then `turn_instructions` adds
  `<storage>/AGENTS.md` and the nearest project `AGENTS.md` after the home file.

## BRIEF-19 (2026-12-01): the child view, built

### Answer 4: the parent's third model request in child_view_probe.ts (EXPLAINED)

The probe now prints every non-child request (`REQ.parent.<n>`: tool count, message count,
roles, head and tail of the last message). Run 2026-12-01: request 1 is the prompt (7 messages,
28 tools), request 2 the Agent result (9 messages, last a tool message `The file is made.` +
agentId + usage), request 3 (11 messages, roles `...,assistant,tool,assistant,user`) is the
original's MEMORY EXTRACTION SUBAGENT: its last user message begins `You are now acting as the
memory extraction subagent. Analyze the most recent ~4 messages above and use them to update
your persistent memory systems.` It is NOT a completion notice turn. It runs after the parent's
turn completed (the probe's `until(parentRequests >= 2)` returned when request 2 started; the
`events` line counts `main:model_request` 2, `main:turn_complete` 1: the extraction posts no
event into the main session), its scripted answer is text only (`parent done`), and nothing of
it is drawn: frames B1, B2, R1 to R4 are unaffected. The port has no such pass (memory is the
coordinator's XKS-Memory); nothing to build.

### Step 1 (plan steps 1 and 2): the relay and the per-child transcripts (DONE)

- chat_subagent.rs: `SubagentChange` (now `Clone, Debug, PartialEq`, no `Eq`) has
  `Prompt { agent_id, prompt }` (posted by `run_child` at every run start, fresh and resumed)
  and `Event { agent_id, event: Box<NetEvent> }`. `run_child` drains the child turn's mailbox on
  a relay thread named `RELAY_THREAD` + space + agent id (`polybius-subagent-relay <id>`), which
  sums the usage as before and forwards every event; `Relay::finish` cancels its stop token
  right after `run_child_turn` returns (queued events are delivered first) and joins it.
- chat_state.rs: `Conversation::child_transcripts: HashMap<String, Conversation>` (cleared by
  `clear`); `Prompt` runs `begin_turn(prompt, &[])` on the child's conversation (made on first
  use), `Event` is applied to it after `renumbered(event, child.turn)` (the child's turn loop
  numbers its events with the parent's turn).
- Test (agent_loop.rs `subagents::background::child_view::a_gated_childs_rows_reach_the_screen_
  while_it_runs_and_its_relay_ends`, the probe's model behind two gates, guarded mode): prompt +
  streaming reply while the first request waits, relay live; the Bash row completed while the
  second waits, relay live; after the answer the child's reply is Done with `The file is made.`,
  2 items, relay gone from `zc_rt::registry::live()`, the file made, the parent's reply holds
  the Agent row only. Passed.
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 134, agent_loop 69, approval 37
  + 1 ignored, bash_tool 20, file_tools 3, home_file 3, tools 3; 0 failed. clippy-mine 0.

### Step 2 (plan steps 3 to 5): the view, sidebar, clicks, keys, `/agents`, reopen (DONE)

Built: chat_view.rs `Ui::child_view: Option<ChildView>` (agent id, own `ScrollState`, load
error), `Ui::subagents_ended_open`, `build` = `main_column` or `child_view` + sidebar (node ids
`CHILD_TRANSCRIPT` 2, `CHILD_HEADER` 3, `SIDEBAR` 4), `sidebar_lines` (lines + click targets:
selected `\u{203a}` accent, ended items above `\u{25bc} Ended (n)` when unfolded, failed status in
the error colour), `click_target(frame, x, y) -> ClickTarget`, `subagent_order`,
`subagent_status_label`, `/agents` in `COMMANDS` (21). chat.rs: `child_view_key`,
`ChildViewKey`, `open_child_view` (store load of an ended child only), `apply_click_target`,
`agents_command`, `saved_subagents` in `reopen_session`; App: view keys first, wheel and paste,
click, draw (stale view closes; the view's scroll metrics), `/agents`, help line. chat_state.rs:
`child_event` sets a tool row's output from its final result (the original's
`applySubagentTranscriptEvent`), `show_child_results` for a restored child. chat_subagent.rs:
`SubagentRowStatus::Lost` (a saved child without outcome). chat_tools.rs + chat_agent.rs: the
screen's tool row stays pending until the handler starts (`tool_call_started` emitted after the
permission; `progress_sink` posts running); the store still records running before the check.

Why the last two: the original's child transcript reducer (app-subagent-transcript.ts
`applySubagentTranscriptEvent`) writes a tool event's string `result.content` into the part's
`output` (A7: `output:` / `(Bash completed with no output)`; the port's rows had no output for an
empty Bash), and the original's `tool_call_started` follows `permission_resolved` (probe event
order), so a call waiting for the user reads `pending` (A4); the port had marked it running
before `execute`. The second change also holds for the main transcript (a main call under the
approval panel now reads pending, as in the original); no existing test depended on it.

Tests (agent_loop.rs `subagents::background::child_view::`, the probe's model at 130x34, rows
compared with the frames):
- `the_view_opens_by_a_click_or_agents_and_leaves_by_escape_or_the_back_row`: A1 sidebar rows;
  either item row targets the child; A2 header rows 1 to 3, prompt at row 6, `\u{203a}` item,
  main transcript hidden; A3 16 typed letters and Enter taken, composer empty, frame equal to
  A2; Escape: frame equal to A1; `/agents` list, `/agents 2` refused, `/agents 1` = A2; the
  back row = A1.
- `the_views_rows_grow_while_the_gated_child_runs`: A2 (no tool row), then A7 (`Tool Bash
  completed`, `command: ...`, `output:`, `(Bash completed with no output)`, no answer yet).
- `a_finished_childs_view_reads_completed_and_stays_open`: B1 (`Inspect notes \u{b7}
  completed`, the answer under the Bash rows, view open, sidebar `\u{25bc} Subagents (0)` /
  `\u{25b6} Ended (1)`), B2 (`Tool Agent completed`).
- `a_reopened_sessions_child_is_listed_ended_and_viewed_from_the_store`: scratch database;
  `reopened.subagents` = the child (general-purpose, Inspect notes, Completed); R1, R2 (item
  above `\u{25bc} Ended (1)`), R3 (loaded on open; header completed; prompt row 6; the Bash rows
  with output; the saved answer: accepted deviation), R4 = R2's frame.
- `a_childs_question_shows_the_warning_row_and_escape_leads_to_the_panel` (build mode): A4
  warning at row 4, prompt at row 7, `Tool Bash pending`, the warning row targets PendingMain,
  Up taken by the view; Escape: A5 panel rows `Allow once`, `Always allow in this project`,
  `> Deny`; allow once, the child goes on.
- Runs: the 6 child_view tests 3 times in a row: 6 passed each. Whole crate
  (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): lib 136, agent_loop 74, approval 37 + 1
  ignored, bash_tool 20, file_tools 3, home_file 3, tools 3 = 276 passed, 0 failed.
  `clippy-mine -p polybius` 0 findings, `fmt-mine` clean, no non-ASCII character in the touched
  files.

Deviations (also in chat_view.rs's module text): `/agents` and `/agents N` (the coordinator's
answer 3; texts are the screen's own: `Subagents of this session (running first):`, `  N.
<description> (<type>, <status>)`, `/agents N opens one read-only; esc returns.`, `No subagent
N: /agents lists them.`; empty: the original's `No subagents yet.`); the reopened child shows its
saved answer; no `Loading subagent output...` (synchronous load); no `Load more` paging; Ctrl+C
and Ctrl+Y copy nothing in the view (no screen selection); F2 works in the view; a click on the
open child again resets its scroll; a reopened child's view loads through `ScreenStore::load`,
whose `discard_admitted_inputs` marks the child's still-admitted inputs discarded (as a resume
of that child would).

Not pinned / not built: the order of several ended children (the probe had one; the port lists
them oldest first); the `lost` status of a saved child without an outcome (`SubagentRowStatus::
Lost`, no probe); a child resumed by SendMessage after a reopen shows only its new runs (its
saved earlier runs are not loaded when its transcript already exists); the error and Retry rows
(no failing store in a test).

## BRIEF-18 (2026-12-01): the two missing profile tests, the child view

### Part 1: the two missing tests (DONE)

Probe: lanes/t3/profile_probe.ts now also prints every task notification a parent request
carries (`P.<turn>.notice`, ids, session and durations masked). Pinned (run 2026-12-01):
`P.shared.permissions` `[{"tool":"Bash","mode":"build"}]` (project `shared` with
`permissionMode: bypassPermissions` asks), `P.yolo-agent.permissions` `[]` (user profile, same
field, no question), `A.made` yolo and sharedproject true, both `C.*.second.last` `(Bash
completed with no output)`; `P.bg-worker.result` the launch text (`Async agent launched
successfully.` ...), `C.bg.*` (agent prompt `\nMARK:bg\n\nNotes:`, every tool, prompt last),
`P.upper.notice` `<summary>Agent bg-worker task &quot;Run bg-worker&quot; completed.</summary>
\n<result>child bg done</result>\n<usage><subagent_tokens>2</subagent_tokens><tool_uses>0
</tool_uses><duration_ms>N</duration_ms></usage>`.

Tests (new, no product code changed):
- approval.rs `a_project_profiles_bypass_is_stripped_and_its_child_asks`: scratch storage root
  and project (user `yolo-agent` and `shared`, project `shared` with the bypass), scratch HOME
  for the commands; one panel in the whole turn, origin row `Agent shared: Run shared` above
  `touch made-by-sharedproject`; allowed once; the project's prompt in the child's system
  message; both files made; both children read `(Bash completed with no output)`; the parent
  stays build; threads ended. The user's identical field is the control inside the test.
- agent_loop.rs `subagents::background::a_background_profile_launches_without_the_flag_and_its_
  notice_arrives`: the Agent call has no `run_in_background`; launch text = `resultLaunched`
  with the id and output file; the child's request (prompt, tools = the parent's minus Agent,
  SendMessage, EnterPlanMode, ExitPlanMode, plus RespondToCoordinator); registry running and
  backgrounded; one wake; `wait_for_threads` true; the idle notice turn carries the pinned
  notice; output file `child bg done`; registry completed; one child request. The test's
  `Duo` router takes a mark now (`Duo::marked`), as a profile's child has no built-in prompt.
- Runs: both tests plus the 5 profile tests, 5 times: 5/5 (agent_loop 6 passed, approval 1
  passed each time). `clippy-mine -p polybius`: 0 findings; `fmt-mine` clean; no non-ASCII
  character in the touched files.
- Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): 258 passed (lib 124, agent_loop 68,
  approval 37 + 1 ignored, bash_tool 20, file_tools 3, home_file 3, tools 3), 0 failed.

### Part 2: the child view (PINNED; NOT BUILT: stopped on context)

Probe: lanes/t3/child_view_probe.ts (`HOME=$PWD/lanes/t3/scratch/child-view-probe/home ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t3/child_view_probe.ts`): the real bootstrap app with a
scripted model (parent: Agent `description: Inspect notes`, `prompt: Make the file, then
report.`; child: Bash `touch made-by-child` behind a gate, then `The file is made.` behind a
second gate), the original's `TuiApp` rendered by opentui's `testRender` (130x34) on the app's
`readSubagents` / `readSubagentTranscript` / session events, driven by mock keys and mouse.
Frames go to `lanes/t3/scratch/child-view-probe/frames.txt` (`<label>|<row>|<text>`), stdout
keeps the facts (`D.*` directory items, `PERMISSION`, `DONE`). Run 2026-12-01: DONE.

Pinned (escapes: `\u{2190}` left arrow, `\u{b7}` middle dot, `\u{203a}` single right angle,
`\u{25b6}` / `\u{25bc}` triangles, `\u{2014}` em dash):
- Directory item (`D.running`, `D.ended`): `title` = the Agent call's description,
  `subagentType`, `status` running -> `success` (label `completed`), `summary` = the answer.
- Sidebar (A1, R2): running child `\u{b7} Inspect notes` / `  general-purpose \u{b7} running`;
  the selected one `\u{203a} Inspect notes` (accent). Ended children only after a click on
  `\u{25b6} Ended (n)` (then `\u{25bc} Ended (n)`), listed above that toggle row, after the
  running ones. After an end the header is `\u{25bc} Subagents (0)`.
- Opened ONLY by a mouse click on a sidebar item (either of its two rows); no key, no command.
- The view replaces the whole main column (transcript, approval panel, queue, composer and status
  row are hidden): row 1 `\u{2190} Main conversation` (accent, clickable: back), row 2
  `Inspect notes \u{b7} running` (`<title> \u{b7} <status label>`, truncated to the content
  width), row 3 `Read-only \u{b7} Esc to return` (muted), then the child's transcript: its prompt
  as a user row (`  Make the file, then report.` at row 6), tool rows, the answer. Status labels:
  running, waiting, blocked, completed (success), failed, cancelled, lost. Texts not seen in the
  probe but in the copy: `No output yet.` (empty), `Loading subagent output...`, `Subagent output
  unavailable. <error>` + `Retry` (click: load again).
- Live (A4, A7, B1): the rows grow while the child runs (`Tool Bash pending` / `command: touch
  made-by-child` as soon as the call is scheduled; `Tool Bash completed` / `output:` / `(Bash
  completed with no output)` and `The file is made.` after); at the end the header reads
  `Inspect notes \u{b7} completed` and the view stays open.
- Typed input while open (A3, A6): dropped; the main composer is empty afterwards. Keys
  (app-keyboard.ts, read): Escape = back; Ctrl+C / Ctrl+Y copy the selection (never quit);
  up, down, left, right, pageup, pagedown, home, end scroll the view; the sidebar shortcut keys
  work; every other key is consumed. This check comes BEFORE the approval panel's keys.
- The child's approval (A4, A5): the request goes to the main approval panel (hidden while the
  view is open); the view shows a 4th header row `Main conversation needs your input \u{2014}
  return to respond` (warning, clickable: back; also while a selection panel is open) and its
  rows move down one. Escape returns to the main view with the panel (`> Deny` preselected).
- Leaving (B2, R4): Escape or a click on the back row; the main view is as it was.
- Reopened session (R1 to R3): sidebar `\u{25bc} Subagents (0)` + `\u{25b6} Ended (1)`; unfold,
  click the item: the view loads the saved child (prompt row, `Tool Bash completed` with its
  output). The original showed NO final answer here: its persisted answer is replaced by an
  empty stream placeholder whose replay holds no text under the scripted (non-streaming)
  executor. A live model streams the text, so the port should show the saved answer (deviation
  to state when built).

Build plan (for the next piece; nothing of it is written):
1. chat_subagent.rs `run_child`: the child's private mailbox drained by a relay thread
   (`zc_rt::registry::spawn("polybius-subagent-relay", ..)`, `Mailbox::recv(&stop)` delivers
   queued events before `Cancelled`), which sums the usage as now and forwards every event as
   `NetEvent::Subagent { turn, change: SubagentChange::Event { agent_id, event: Box<NetEvent> } }`;
   stopped and joined right after `run_child_turn` returns. `SubagentChange::Prompt { agent_id,
   prompt }` at every run start (fresh and resumed). `SubagentChange` then loses `Eq`.
2. chat_state.rs: `Conversation::child_transcripts: HashMap<String, Conversation>`; `Prompt`
   begins a turn there, `Event` is applied with its turn set to that conversation's turn.
3. chat_view.rs: `Ui::subagent_view: Option<String>` (agent id), `Ui::subagents_ended_open`; the
   view branch of `build` (header rows above, `transcript_lines` of the child in the TRANSCRIPT
   scroll node over a second ScrollState); sidebar: selected marker, ended items when unfolded,
   a function giving the line of every clickable sidebar row (item, toggle) and a sidebar NodeId.
4. chat.rs: `click` on sidebar items, toggle, back row, warning row; `key` with the view open
   first (Escape back, scroll keys on the child's ScrollState, Ctrl+C no quit, rest swallowed);
   reopen: rows from `ScreenStore::child_sessions` + the restored Agent parts, the transcript
   from `ScreenStore::load(child id)` + `Conversation::restore` on open.
5. Tests (agent_loop.rs, scripted model): open and leave (click and Escape, typed keys
   dropped); rows grow while a gated child runs; a finished child; a reopened one; the warning
   row while a child's approval waits.

## BRIEF-17 (2026-12-01): custom agent profiles (part 1 DONE; STOP: report; part 2 not started)

### Facts pinned on the original (lanes/t3/profile_probe.ts)

Run: `HOME=$PWD/lanes/t3/scratch/profile-probe/home ./x js --preload ./lanes/t3/sea_stub.ts
lanes/t3/profile_probe.ts` (scratch HOME, scratch project `lanes/t3/scratch/profile-probe/
project`, added directory `extra-dir`; a new session id per run because the app also saves into
the scratch HOME's database). Texts: `./x js lanes/t3/profile_texts_probe.ts`.
- Where (`L.names`): `*.md`/`*.markdown` (any case) directly in `<storage>/agents` (user; the
  storage root is `~/.zcodium`), `<cwd>/.zcode/agents` (project), `<added dir>/.zcode/agents`
  (project, name `<dir basename>/<name>`; the cwd itself skipped). Not read: subdirectories,
  `.txt`, `<storage>/cli/agents`, `~/.zcode/agents`. Each directory in `localeCompare` order
  of the paths. `<storage>/v2/agents-state.json`: `disabledAgentIds` (`user:user:<name>`)
  drops a user profile; `builtInModelSelectionOverrides` sets the built-ins' models.
- Precedence: `normalizeAgentProfiles` = built-ins, then user files, project files, added
  directories; a later same name replaces the earlier in its place (project `general-purpose`
  and user `Explore` shadow the built-ins in their places; of two project files with one name
  the later file wins). Listing (`P.reviewer.listing`): sorted by name, `- <name>:
  <description>` plus ` (Tools: ...)` when the profile has a tools list (filtered: plan tools
  and disallowed tools removed, Agent kept).
- Fields: description (`\n` written as backslash-n becomes a newline); tools (comma or white
  space separated or a YAML list, `Name(pattern)` reduced to Name; `tools: []` is an empty list
  and, like a missing or bare `tools:`, inherits every tool); disallowedTools; model
  (`provider/model`, `thoughtLevel` -> reasoning level; the child requests that model; an unknown
  provider fails the Agent call with the registry's text); color (UI); maxTurns (no reader);
  injectAgentsMd false (no AGENTS.md block in the child); background true (async launch);
  permissionMode for user profiles (plan: child in plan mode, its non-read-only Bash refused
  `Plan mode only allows read-only, non-destructive tools`, plan reminder after the prompt;
  bypassPermissions: no question), stripped for project profiles (a project bypass asks in build
  mode); skills (adds `Skill` to the tools, filters the child's skill listing: no listing when
  none match); body trimmed = the child's agent prompt (2nd system message `\n<body>\n\nNotes:`).
  Agent tool definition unchanged (no names, `subagent_type` a plain string).
- Broken files (`L.diagnostics`, `L.warnings`): missing front matter, missing name or
  description, invalid mcpServers leave the profile out; invalid memory scope keeps it; each is
  logged `Agent profile diagnostic` (code, message, path) at every app creation; nothing on the
  screen.
- Reload: only at app creation (start, `/new`, `/clear`, `/resume`, `/fork`); between turns of
  one run a new file is unknown (`Agent type 'late' not found. Available agents: ...`). After a
  reload the next request carries the delta by names: `New agent types are now available for
  the Agent tool:\n- late: Added between turns.\n\nThe following agent types are no longer
  available:\n- yolo-agent\n\nThis is ambient context \u{2014} ...`; a changed description of a
  kept name (Explore back to built-in) is not announced.

### Done so far

- zc-core (tests pass, 0 diagnostics): `subagent/profile.rs` loader `load_zcode_agent_profiles`
  (ported from bootstrap/src/subagents.ts + runtime-subagents/index.ts; migrations applied in
  memory, nothing written); `runtime/methods/subagent.rs` (part: `resolve_subagent_permission_
  mode`, `resolve_subagent_execution_state`, `resolve_subagent_tool_allowlist`);
  `runtime/helpers/subagent_selection.rs` (whole); `subagent/runner.rs` + `resolve_allowed_tools`.
  6 new tests; the loader test reproduces the probe's names, whole profiles, diagnostics and
  overrides exactly. Also `FilteredSkillPort` (runtime/methods/subagent.rs).
- polybius: chat_session.rs (`with_agent_profiles`, `load_agent_profiles` also in `reset`,
  `agent_definitions`, `agent_profile_notices`, `default_agent_storage_root`; a child shares the
  parent's profiles); chat_agent.rs (the listing and compaction read `agent_definitions`;
  `TurnInput::CoordinatorInput` for a child's turn: its first reminders follow its prompt, as
  the original's `coordinator_input` presentation, probe `C.planner.users`; before, a plan
  child's plan reminder stood in front of its prompt); chat_subagent.rs (the port's types from
  the session; per profile: mode via `resolve_subagent_permission_mode`, skills via
  `FilteredSkillPort` and the filtered listing, model id via `resolve_subagent_selection`;
  `child_tool_names` through `resolve_allowed_tools` + `resolve_subagent_tool_allowlist`: an
  empty `tools: []` now inherits, before it gave the child no tools); chat.rs (the screen loads
  `~/.zcodium` or `ZCODE_STORAGE_DIR` profiles at the start; diagnostics as dim notices at the
  start, after `/new`, `/clear` and every reopen).

### Tests (part 1)

- zc-core 6 new: `subagent::profile::tests::the_loader_reads_the_directories_the_original_reads`,
  `markdown_names_match_as_the_originals_pattern`, `runtime::methods::subagent::tests::{a_profile_
  changes_the_parents_mode_only_by_its_permission_mode, the_allowlist_inherits_or_follows_the_
  profile}`, `runtime::helpers::subagent_selection::tests::{the_profile_wins_over_the_parent_and_
  an_override_over_both, an_unresolvable_selection_fails_with_its_reason_and_never_falls_back}`.
- agent_loop.rs `subagents::profiles` 5 new, real loop, scripted model, scratch storage root and
  project: `custom_profiles_are_listed_and_started_with_their_prompt_tools_and_model` (whole
  listing text; reviewer: model `glm-alt`, agent prompt, tools Read/Glob/Bash/Write in parent
  order; the user's Explore and the project's general-purpose shadow the built-ins with their own
  prompt and tools; `tools: []` inherits), `a_profiles_permission_mode_sets_its_childs_mode`
  (plan child: plan reminder after the prompt, `touch` refused with the pinned text, no file;
  bypassPermissions child: the command runs without a question; parent stays build),
  `a_profile_with_skills_sees_and_loads_only_those` (listing names alpha only, gamma refused
  `Skill is not allowed for subagent`), `a_broken_profile_is_a_notice_at_the_start_and_at_every_
  new_session`, `profiles_change_between_sessions_not_between_turns` (same session: no
  announcement, `Agent type 'late' not found. Available agents: ...`; after a reopen: the delta
  with `late` added and `yolo-agent` removed).
- Control: with the child model forced to the parent's and the child's reminders put before its
  prompt, 2 of the 5 loop tests fail (run, then reverted).
- Counts (`ZC_LANE=t3 ./x test -p <crate> --no-fail-fast`): zc-core 244 passed, 0 failed;
  polybius 256 passed (lib 124, agent_loop 67, approval 36 + 1 ignored, bash_tool 20,
  file_tools 3, home_file 3, tools 3), 0 failed. agent_loop repeated 5 times: 5/5. Clippy
  (`clippy-mine` polybius, zc-core): 0 findings; `fmt-mine` clean; no non-ASCII character in the
  touched files.

### Decisions and deviations (part 1)

- Broken files: the original only logs `Agent profile diagnostic`; the screen has no log and
  shows each as a dim notice `Agent profile diagnostic: <message>` (start, `/new`, reopen).
- A directory or file that cannot be read: the original's app creation fails; here one
  `agent_read_failed` diagnostic (`Failed to read agent profiles: <path>: <io error>`).
- Legacy provider ids: the original rewrites the user's files and the state file in place
  before reading; the screen applies the same migrations in memory and writes nothing.
- Model: the profile's model id on the screen's endpoint; the provider (an unknown one fails in
  the original: `Provider Registry ... nowhere`) and `thoughtLevel` are ignored (R-PROF-1).
- Not ported: plugin agents, added directories (`--add-dir`, the loader supports them),
  `memory` (persistent agent memory), `mcpServers` (the child borrows the parent MCP tools its
  tool list allows), `maxTurns` (no reader in the original), `color` (no colored rows yet).
- The loader lives in zc-core `subagent/profile.rs` (R-PROF-2).

### Live check (coordinator)

Put `~/.zcodium/agents/reviewer.md` (front matter `name: reviewer`, `description: ...`,
`tools: Read, Grep, Glob`) or `<project>/.zcode/agents/...` in place, start the screen, ask
"Use the reviewer agent to look at README.md". The first request lists `- reviewer: ...
(Tools: Read, Grep, Glob)`; the Agent row runs; the sidebar shows the subagent. A file without
front matter shows `Agent profile diagnostic: Agent Markdown must include frontmatter: <path>`.

### Not verified

A live model run; a profile with `background: true` on the screen (the launch path is the
BRIEF-8 one, unchanged; no new test); a project profile's stripped bypass asking on the panel
(the stripping is pinned in the loader test); the Kelvin-sign file name on a real file system.

## BRIEF-16 (2026-12-01): yolo mode asks nothing about MCP servers either (DONE; STOP: report)

- chat_session.rs `ChatSession::start_unasked_mcp() -> Vec<String>`: when `tui_mode()` is
  Guarded (the yolo switch) or Yolo (Unrestricted), every question still open in
  `mcp_questions()` is answered through `answer_mcp(name, StartOnce)`: the server connects on
  its thread, this run's `McpLaunch` answers keep it (started again after `/new` in every mode,
  as "start once"), the store gets nothing. A server refused in this run is filtered out of
  `mcp_questions()` and stays stopped; a stored "always" never has a question. Build, edit and
  plan (plan on top of guarded included: `tui_mode()` is Plan) return nothing and keep the
  question. One notice per started server: `MCP server <name> started from <file> (<label>: not
  asked)`, label from `chat_view::screen_mode_label` (`yolo` or `Unrestricted`).
- chat.rs `App::tick` calls it on every pass of the loop (tick runs before draw), each text a
  `chat.notice(text, false)`, the choice reset to `MCP_QUESTION_DEFAULT`, the sidebar re-polled.
  One call site covers the start (`--yolo`, `--mode guarded|yolo`, `POLYBIUS_MODE`, the
  project's stored mode, a reopened session's mode), `/new` and the other resets, and every
  switch path (F5, Shift+Tab, `/mode`, `/yolo`, ExitPlanMode on the turn's thread: picked up
  within the loop's 33/200 ms wait).
- chat.rs `pub fn mode_key(session, key) -> Option<String>`: the Shift+Tab and F5 handling moved
  out of `App::key` unchanged; `App::key` now gives a key to it BEFORE the MCP question (decision:
  before, the open question swallowed every key, so no switch was possible while it waited; the
  question uses only Up, Down, Enter, Esc). Tool approvals still take every key first.
- `/help`, the `/yolo` summary, the yolo flash texts and `/mode` texts promise no MCP question:
  unchanged.
- Deviation in wording: the brief says "a dim notice row"; the screen has no dim notice. It is
  `notice(text, false)`, painted in the Warning role like every non-error notice and like the
  other MCP notices (the same call BRIEF-15 used for its "dim" diagnostics).
- Coupling: `start_unasked_mcp` recognises a started server by lane t2's answer text starting
  with `Starting MCP server ` (the other answer, `MCP server is not waiting for an answer`,
  means `/mcp connect` on its thread started it first and gave its own notice). A change of that
  text in chat_mcp.rs drops the yolo notice; the tests below would fail.
- Tests (approval.rs `mod mcp`, +3, helpers `running` = processes whose `/proc/<pid>/cmdline`
  runs the test's stand-in script, `screen_start` = `parse_args` + `apply_start_mode` +
  `start_mcp` + `start_unasked_mcp` on a scratch database, as `App::new` and its first tick):
  `yolo_at_start_starts_a_workspace_server_without_the_question` (build asks and starts nothing;
  `--yolo`: notice, no panel, painted notice row, `mcp__proj__echo` runs in a turn; store trusts
  nothing and a second session object in build mode asks; `--mode guarded` -> `(yolo: not
  asked)`, `--mode yolo` -> `(Unrestricted: not asked)`; project's stored mode yolo -> started),
  `switching_to_yolo_while_the_question_waits_starts_the_server` (plan asks; Shift+Tab -> build
  asks, Down is not a mode key; F5 answers once; F5 off keeps it running and connected, control
  `running >= 1`; `/new` in build starts it again unasked; a changed declaration asks in build;
  Shift+Tab -> yolo answers it), `a_server_refused_in_build_mode_stays_refused_in_yolo` (Esc,
  F5, `/new`, `/mode yolo`: never started, `/mcp list` untrusted, no spawn in the log). Every
  test ends with 0 living members of the stand-ins' process groups and `running == 0`.
- Checks (2026-12-01): `ZC_LANE=t3 ./x mine -p polybius` 0 diagnostics (whole build 0 errors,
  0 warnings); `clippy-mine -p polybius` 0 findings; fmt-mine applied; 0 non-ASCII bytes in
  chat.rs, chat_session.rs, approval.rs. `ZC_LANE=t3 ./x test -p polybius --no-fail-fast`: lib
  124, agent_loop 62, approval 36 passed + 1 ignored (R-MCP-1), bash_tool 20, file_tools 3,
  home_file 3, tools 3: 251 passed, 0 failed, 1 ignored (was 248). `./x test -p polybius --test
  approval -- mcp::` 5 runs in a row: 12 passed, 0 failed, 1 ignored each (1.56 to 1.58 s);
  afterwards 0 processes with an `approval-mcp-*/server.sh` command line.
- Not verified: no painted App (the tick and key routing are covered through `start_unasked_mcp`
  and `mode_key`, which they call; the order "mode keys before the question" in `App::key` is not
  under test); no run on a live model or a real terminal; ExitPlanMode into guarded while a
  question waits is not run (it reaches the same tick call).

## BRIEF-15 (2026-12-01): MCP on the screen (R26 of lane t2)

### Part 1: the core (DONE)
- chat_session.rs: `ChatSession::mcp: Option<Arc<chat_mcp::McpSession>>` (None in every test
  that sets none) and `mcp_launch: Option<Arc<McpLaunch>>` (home, env, this run's answers to
  workspace servers). `start_mcp(home, env) -> Vec<String>` (loads `McpServers`, trusted =
  store's `trusted_workspace_servers` + this run's "start once"/"always" answers, starts; the
  strings are the invalid declarations `<file>: <path>: <message>`), `stop_mcp()` (only the
  owner, i.e. the session holding the launch, stops: a child borrows), `mcp_questions()` and
  `answer_mcp(name, answer)` (part 2's panel), `reset()` (= `/new`, `/resume`, `/continue`,
  `/fork`, reopen) stops the servers and starts them again, `shut_down()` stops them,
  `child()` borrows the parent's `mcp` (no launch).
- chat.rs `App::new`: `session.start_mcp($HOME, std::env::vars())` after the `--resume` reopen
  (so the servers start once), each diagnostic a dim notice. Exit: `app.session.shut_down()`
  (existing call) now stops them. Sidebar poll in `tick` every 1,000 ms (`MCP_POLL`).
- chat_agent.rs `run_turn_on` -> `offer_mcp_tools`: `wait_ready(&spec.cancel)` (Escape ends the
  wait, turn_loop's first check then returns Stopped), then `register` every
  `mcp.tool_entries()` after the built-in and memory tools (O5), every top-level turn (prompt,
  notice, subagent message). Child turns do not come here.
- chat_subagent.rs: a child's tools get the parent's MCP entries before `retain(child_tool_names
  (host.tool_names, profile))`; host.tool_names holds the parent's offered MCP names. Pinned by
  reading the original (core/src/runtime/methods/subagent.ts `resolveSubagentToolAllowlist`,
  `shouldBorrowParentMcp`): a profile that inherits ("*" or none) gets all of them, a profile
  list only those it names, built-in Explore none. Not run against the original (no probe).
- chat_tools.rs `execute`: for an MCP tool, `fields.display` (every outcome, failed and denied
  too) and `fields.serialization` (completed only) from `mcp.result_fields`.
- chat_view.rs: `Ui::mcp: Vec<chat_mcp::SidebarLine>`; sidebar section `\u{25bc} MCP` after the
  subagents (the original's order: status, subagents, MCP, files, todos), tones Text, TextMuted,
  Success, Accent, Error (danger), Warning; left out while `Ui::mcp` is empty (no MCP session).
- Tests (crates/polybius/tests/approval.rs `mod mcp`, stand-in sh server in a scratch dir under
  CARGO_TARGET_TMPDIR, scratch HOME, workspace with its own `.git`, env PATH + scratch HOME, each
  test ends with 0 living members of the stand-ins' process groups by /proc):
  `an_mcp_call_asks_then_runs_and_the_next_request_reads_its_result` (panel, "Allow once",
  result `echo: hi`, MCP tools last in the server's order, description + parameters),
  `yolo_runs_an_mcp_tool_unasked_and_the_part_keeps_its_display` (display + serialization),
  `always_allow_on_an_mcp_tool_is_stored_for_that_tool_only` (scratch db, second session object:
  echo unasked, slow asks; `/permissions` text), `a_call_that_outlives_its_timeout_fails_and_
  cancels_on_the_server`, `a_server_that_fails_at_start_is_shown_and_the_turn_runs` (painted
  sidebar rows), `escape_cancels_an_mcp_call_and_the_server_keeps_running` (row `MCP tool
  mcp__mine__slow was cancelled`, server got notifications/cancelled, next turn's request
  carries that text as call_1's result), `a_new_session_restarts_the_servers_and_leaving_
  stops_them` (`/new` through `chat::session_command`). 7 passed; plus 1 IGNORED test
  `a_call_that_outlives_its_timeout_reads_the_executors_text` (fails 8 of 8 runs: the port's
  model text is `MCP error -32001: Request timed out`, the original's `Tool execution timed out
  after 1200ms`; lane t2's race, REQUESTS R-MCP-1).
- Deviations: sidebar poll 1,000 ms (original 5,000 ms); the MCP section is absent when the
  session has no MCP (the original always draws it; tests and `features.mcp` sessions keep
  their sidebar); `/new` stops the servers on the drawing thread (the kill sequence waits
  250 ms after SIGINT and 750 ms after SIGTERM for a server still alive: up to 1,000 ms plus
  its 250 ms check).
- Not done in part 1: the O5 order with the memory ON is not run (memory tests start a thread
  the test cannot join); it follows from registration order (memory entries in
  `ChatTools::new`, MCP entries registered after).

### Part 2: the question, the sidebar, `/mcp` (DONE; STOP: report)
- chat_approval.rs: `mcp_question_panel(question, selected, content_width) -> BottomPanel`
  (title `Start MCP server <name>?`, warning border, `q.rows()` with the last (warning) line in
  Warning, the three answers `> ` / `  ` as the approval panel's decisions, help row
  `MCP_QUESTION_HELP` = `Up/Down choose, Enter confirms, Esc does not start it`, status row
  `MCP server <name> waits for your answer; the session runs without it until then.`),
  `mcp_question_key(key, &mut selected) -> Option<WorkspaceServerAnswer>` (Up/Down round,
  Enter = selected, Esc = Do not start), `MCP_QUESTION_DEFAULT = 2` (opens on "Do not start" as
  the approval panel opens on Deny). All texts new (O2 is not in the original).
- chat.rs: `mcp_question_key(session, key, &mut choice) -> Option<Option<String>>` and
  `mcp_command(session, args) -> String` (pub, tested); `App::draw` shows the first open
  question when no approval waits; `App::key` gives it every key while open (as the approval
  panel); paste is dropped while it is open; the answer is a notice. `/mcp [args]` runs
  `mcp_command` on a registry thread, the answer comes back as `NetEvent::Notice` (as
  `/memory`); no MCP session: `MCP is not available in this client.`.
- chat_view.rs: COMMANDS 19 -> 20 (`/mcp`, "Show or manage MCP servers: /mcp
  [list|status|connect|disconnect]"); `/help` lists it through COMMANDS (the screen's help
  format, not the original's one-line `MCP_HELP_LINE`; the summary is the original's).
- chat_session.rs: this run's answers live in `McpLaunch` (name, digest, answer): start once and
  always start again after `/new` without a question, do not start is not asked again in the
  run; a new screen (new launch) asks again unless "always" was stored. `/mcp connect` of a
  waiting server starts it for that session only (not remembered for `/new`).
- Tests (approval.rs `mod mcp`, +2): `a_workspace_server_asks_before_it_starts` (painted panel;
  Esc = not started, no process, `/mcp list` `untrusted`, not asked after `/new`; Down+Enter =
  start once, the turn calls `mcp__proj__echo`, started again after `/new`, a new screen asks
  again; Up+Enter = always, stored, a second session object starts it unasked; a changed
  declaration (env key) asks again and starts nothing), `the_mcp_command_answers_as_the_original`
  (`""`, list, status, LIST, disconnect/connect mine, connect/disconnect nope, bogus, connect
  without a name, connect of a waiting workspace server, no MCP session, `/mcp` in COMMANDS with
  the original's summary). Sidebar painted in `a_server_that_fails_at_start_is_shown...`.
- Checks (2026-12-01): `ZC_LANE=t3 ./x mine -p polybius` 0 diagnostics; `clippy-mine -p
  polybius` 0 findings; fmt-mine applied; no non-ASCII byte in changed files.
  `ZC_LANE=t3 ./x test -p polybius --no-fail-fast`: lib 124 passed, agent_loop 62, approval 33
  passed + 1 ignored (R-MCP-1), bash_tool 20, file_tools 3, home_file 3, tools 3; 248 passed,
  0 failed, 1 ignored.
- Not verified: no run on a live model or a real terminal (the App's draw/key path of the
  question and the `/mcp` thread are covered through the pub functions they call, not by a
  painted App); the O5 order with memory on (see part 1); subagent MCP borrowing not run in a
  test.

## BRIEF-14 (2026-12-01): the result fields, the reopen hydrator, R23 and R24 calls (DONE)

Pinned by lanes/t3/result_fields_probe.ts (`./x js`; parts A metadata, B hydrator + stale guard,
C serializeOutput without an artifact store).
- zc-core (all t3's): `tool/read_file_state_metadata.rs` (whole file: `PersistedReadFileStateTool`,
  `PersistedReadFileStateMetadata::to_value` in the original's key order with integer numbers,
  `create_read_file_state_metadata` (Read: output by `ReadOutput`, key from the RAW input's
  offset/limit), `_from_entry`, `parse_read_file_state_metadata`); `agent/read_file_state_hydrator.rs`
  (`hydrate_read_file_state(&[Vec<HistoricalToolPart>], &mut map)`: clear, dedupe per message,
  Read needs whole-window input and record, Write/Edit/workflow need the same tool; counts;
  the caller picks the active messages); `executor/result_serialization.rs` (`serialize_output`
  without an artifact store, `ToolResultSerialization::to_value` = truncated, originalBytes,
  returnedBytes, budgetStrategy, artifactPath?); `executor/result_content_projection.rs` (the
  pieces it uses). `ToolExecutionContext::record_read_file_state_metadata`
  (`ReadFileStateMetadataRecorder`, `None` in `new`); read.rs records at both returns, write.rs
  and edit.rs after their state update (`update_read_file_state_after_*` return the entry;
  `write::record_read_file_state_metadata` shared).
- polybius: `ToolOutcome::fields: chat_store::ToolResultFields`; `ChatTools::completed` reads the
  model text from `serialize_output` (budgets apply now; the saved model content is the
  serialized one where it differs from the output) and sets `serialization` + `display`
  (`create_tool_result_display` as JSON); `run_call` installs the recorder, takes
  `take_handler_telemetry` right after the handler, measures the permission wait and the total
  from the registry lookup, and on success sets `read_file_state` and `perf` (`tool_performance`).
  Turn loop: `tool_settled_with(id, &execution, &outcome.fields)`. Reopen: `reopen_session` calls
  `ChatSession::restore_read_file_state(loaded)` (items after the last compaction with a summary,
  kept rounds excluded; each reply one message). Restored rows draw a saved `file_diff` display
  (`format_file_diff_display`). R24: `checkpoint_command` uses `rewind_with_notice`; the second
  `store.load` is gone (`rewind_notice(chat, session, body)`).
- Tests: zc-core `serialization_is_the_originals` (C1-C7), `the_saved_parts_restore_as_the_original`
  (B1: 5 restored, 1 range skipped; dedupe, wrong tool, missing revision, not completed),
  `a_record_is_written_and_parsed_as_the_original` (key order, numbers, FillWorkflowHole refused).
  agent_loop (+4): `sessions::result_fields::an_edit_after_a_reopen_needs_no_read_while_the_file_is_unchanged`
  (scratch db and workspace; Read + Edit; saved metadata keys `schemaVersion, [display,]
  serialization, readFileState` (lane t2's row shape), readFileState key order, revisionId =
  `mtime:<mtimeMs>:size:<sizeBytes>`, Edit's mtime = the file's; reopen -> Edit without Read
  succeeds; file changed -> the original's stale text `<tool_use_error>File has been modified
  since read, either by the user or by a linter. Read it again before attempting to write
  it.</tool_use_error>`, file untouched), `..::a_reopened_edit_draws_its_diff_and_a_range_read_restores_nothing`
  (saved states Read/Edit/range Read; reopened rows' diff boxes equal the live ones; only the
  whole-file state restored; the range-read file answers the never-read text),
  `compaction::a_reopened_session_restores_what_was_read_after_its_last_compaction` (live state
  cleared by `/compact`; reopened: only the file read after it),
  `notices::a_bash_result_carries_its_performance_and_serialization` (perf keys `totalMs,
  detail`, exitCode 3; serialization artifact budget; a refused call has no fields).
  Controls: without the reopen hydration 2 of 2 result_fields tests fail; without the boundary
  the compaction one fails; restored, all pass.
- Counts: `-p zc-core` 238 passed; `-p polybius` lib 120, agent_loop 62, approval 24, bash_tool
  20, file_tools 3, home_file 3, tools 3 = 235 passed, 0 failed. clippy-mine polybius and zc-core
  0, fmt-mine clean, 0 non-ASCII in the touched files and the probe.
- Deviations: no artifact store on the screen, so an over-budget result is cut with the
  original's `[Tool output truncated by resultBudget: ...]` suffix (Bash 30,000 bytes from the
  tail, Grep/Glob 20,000 from the head) instead of a `<persisted-output>` preview with a file;
  no `tool_reference`/CUA projection and no hook contexts (nothing on the screen produces them);
  a reopened reply counts as one assistant message for the dedupe (call ids are unique in it);
  the restored workflow-draft entries have no `sourceTool` (the port's enum has none).
- Not verified: no live model; the lib test `chat_mcp::tests::the_session_starts_asks_calls_and_stops`
  (lane t2's) failed once in a full run while lane t2 edited, passed alone and in the next run.

## R27 (coordinator 13:55, the user's order): settable automatic compaction and the guard (DONE)

- Setting: `ChatOptions::auto_compact` from `--auto-compact 75|80|90|95|off` and
  `POLYBIUS_AUTO_COMPACT` (lane t2's `parse_auto_compact`; errors prefixed `--auto-compact: `
  and `POLYBIUS_AUTO_COMPACT: `; the flag wins). `chat::apply_start_auto_compact` (option, else
  95). `ChatSession::set_auto_compact` / `auto_compact` (in `CompactPolicy`);
  `SessionCompaction::windows_only` keeps it (child sessions, `/new`, reopen);
  `SessionCompaction::auto_threshold()` = setting's share of the window, capped at the full
  limit (as `decide_with_setting` compares), `None` off. `Conversation::auto_compact`
  (sidebar mirror), `auto_compact_setting()`, `auto_compact_threshold()`.
- `/autocompact [value]`: `chat::auto_compact_command(argument, chat, session) -> Result<String,
  String>` (sets the session's server window from the conversation first). Texts: set
  "Automatic compaction at 90%: from 184,320 tokens of the 204,800-token window. Kept for this
  run." / "Automatic compaction is off: a context of 203,800 of 204,800 tokens stops the request;
  /compact still works. Kept for this run."; bare "Automatic compaction: 90% of the
  204,800-token window, at 184,320 tokens. Context in use: none measured yet. /autocompact
  75|80|90|95|off changes it." (off: "Automatic compaction: off. Window 204,800 tokens; a context
  of 203,800 tokens stops the request. Context in use: 18,000 tokens. ..."); bad value: t2's text
  as an error notice. In COMMANDS (19) and `/help`.
- Sidebar: row `compact` after `window`: `95% (194.6K)` / `off` (`chat_view::auto_compact_value`).
- Turn loop: `check_context` uses `decide_with_setting`; `CompactDue` -> rapid-refill check
  (`evaluate_rapid_refill`) -> compaction (`CompactTrigger::Auto { tokens, threshold }`);
  `ContextFull` -> the guard `context_full`: `recorder.step_started` (so the saved turn's
  assistant message carries the error), `NetEvent::ContextFull { turn, text, first_request }`,
  `TurnEnd::Failed(context_full_text(..))`. `first_request` (first request of a prompt turn):
  `Conversation::ended` removes the prompt and its reply, adds an error notice with the text,
  sets `returned_prompt`; the App puts it into the input box in front of what was typed.
  `context_overflow`: `reactive_allowed()` false -> the guard with counts from the endpoint's
  message (`chat_agent::overflow_counts`, "(N tokens)" twice), else measured tokens and the
  session window; nothing compacts. `compact()`'s job threshold = `auto_threshold()`.
  The screen no longer calls `auto_threshold` or `CompactPolicy::decide`.
- Tests (agent_loop `mod compaction` 7 -> 12): the 95% default compacts at 194,560 minus the
  estimate after the answer (bisection) and not one token below; 75/80/90 compact at
  153,600/163,840/184,320 minus the same estimate and not one token below; off: no compaction
  below 203,800, the guard at 203,800 mid-turn (2 requests, `Failed`, reply phase Failed, nothing
  handed back); off before a prompt's first request: 0 requests for it, prompt back
  (`returned_prompt`), history unchanged, error notice, the saved reply error = the text, then
  `/compact` works and the prompt sent again starts at the summary; off + llama.cpp overflow:
  "Context is full (210,000 of 204,800 tokens)...", 3 requests total, 0 summaries, prompt back;
  option/variable/command precedence and texts, child and reset keep the setting, painted
  sidebar row (`compact 95% (194.6K)`, `80% (163.8K)`, `off`). Updated: the 170,800 test (now
  194,560) and the option test (180,000 -> 171,000, usage 175,000).
  Control: with the guard and the off-overflow path disabled, 3 of 12 fail; restored 12/12.
- Counts: `-p polybius` lib 116, agent_loop 57, approval 24, bash_tool 20, file_tools 3,
  home_file 3, tools 3 = 226 passed, 0 failed. clippy-mine polybius 0, fmt-mine clean, 0
  non-ASCII in the 7 touched files.
- R28 calls (coordinator 14:08, DONE): `apply_start_auto_compact` = option/variable, else
  `store.project_auto_compact(working_directory)`, else 95; `/autocompact VALUE` with a saving
  store calls `save_project_auto_compact` (its error is the command's error) and answers without
  " Kept for this run."; without a store (saving off) the suffix stays and nothing is stored.
  Test `the_setting_is_stored_for_the_project_and_loaded_at_start` (scratch db, three scratch
  directories): stored 80 -> a second session object starts at 80, reset keeps it, the option
  `off` wins and is not stored (store still 80), another directory 95, saving off stores nothing.
  Control: load pointed at another directory -> the test fails; restored, 13/13 compaction tests.
- App paths (the composer receiving the prompt) built and compiled, not run in a terminal test.
- Decisions: the guard's prompt hand-back also applies to the off-overflow at the first request
  (nothing was answered). The live conversation drops the stopped prompt, the saved session keeps
  it with the failed reply (ordered: the turn recorded as failed), so a reopened session shows
  and sends it once more as history.

## BRIEF-13 (2026-12-01): compaction on the screen (R23b part A), then the result fields

### Part 1: R23b part A (DONE)

- `crates/zc-tui/src/app_compact_timeline.rs`: the whole of app-compact-timeline.ts (command
  text, local and payload entries, upsert, Ctrl-R retry command, failing the running entry,
  error text, the two apply functions over `&mut Vec<Message>`). Pinned by
  lanes/t3/compact_timeline_probe.ts (`./x js`); 4 tests.
- Option: `ChatOptions::context_window` from `--context-window N` / `POLYBIUS_CONTEXT_WINDOW`
  (lane t2's `parse_context_window_option`; the variable's error is prefixed
  `POLYBIUS_CONTEXT_WINDOW: `; the flag wins over the variable). `Conversation::
  context_window_option` makes `Conversation::context_window()` (sidebar window row, context
  meter) the option's; `server_context_window()` is the server's.
- Session: `ChatSession::compaction` (`SessionCompaction { policy: CompactPolicy, last_answer:
  Option<AnswerUsage>, window_option, server_window }`); `set_context_window_option`,
  `set_server_context_window` (the screen sets it before every launched turn and every
  `/compact`), `context_window()`. A child gets the parent's windows and a fresh policy; `reset`
  (new or reopened session) keeps the windows only.
- Turn loop (chat_agent.rs): `policy.begin_turn()` at turn start; before EVERY request
  `check_context` = `policy.decide(DecideInput { history: request (prefix included, normalized),
  window, max_output: --max-tokens, last_answer: the session's last usage at the index of the
  request's newest assistant message })`; rapid refill blocked -> the turn fails with
  `rapid_refill_error_text()`; due -> `chat_agent::compact(CompactCall { session, trigger:
  CompactTrigger::Auto(decision), history })`. `run_step` clears `last_answer` at its start and
  sets it at `FinishStep` (input, output, total of `step_usage`). `tool_batch_done()` after each
  finished tool batch. A failed step whose message `is_context_overflow` accepts ->
  `take_reactive_attempt()` -> `compact(.., Reactive, ..)` -> the turn fails with
  `MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE`; any other failure keeps the endpoint's text.
- THE ONE FUNCTION part B fills: `chat_agent::compact(CompactCall) -> CompactOutcome`; today
  only `CompactOutcome::NotBuilt`. The screen's line: `compact_not_built_text(trigger, window)`
  (prefix `COMPACT_NOT_BUILT` = "Context compaction is not built into this build yet"): automatic
  (once per turn, not an error, names count, source, threshold, window; the turn goes on),
  reactive (then the overflow failure), manual ("/compact changed nothing.").
- Commands: `/compact [instructions]` and `/compress` (any case, `parse_compact_command`) are
  caught at the top of `App::command` (typed or picked from the command panel): while a turn
  runs they are queued (`queue_input`, ticket `None`: no ledger row), else `chat::compact_command
  (line, chat, session, prefix) -> Option<TurnEnd>`: no message row; `Conversation::
  begin_compaction(command)` (a running `Item::Compaction`), `compact(.., Manual { instructions
  }, ..)`, NotBuilt -> `fail_compaction(reason)` + an error notice (the original's lastError),
  `Some(TurnEnd::Failed(reason))`. A dequeued `/compact` runs the same and the queue behind it
  follows that end (`after_turn`). Input history records the line (submit's slash path). Listed
  in `COMMANDS` (after /fork) and in `/help`.
- Ctrl-R (D6.6, app-keyboard.ts): with a failed or interrupted entry
  (`Conversation::retry_compact_command`) it runs that command again; while a turn runs the
  status says `Agent is still responding.`.
- Separator row: `Item::Compaction(Box<TimelineMessage>)`, drawn by `chat_view::compaction_row`
  (one cell padding + `chat_compact::separator_row` for the transcript text width; failed in the
  warning colour, started/retrying accent, else muted; one empty row after). Not sent
  (`history_messages`), no reminder entry, not saved (part B).

Tests (agent_loop 45 -> 49, `mod compaction`; scripted model, scratch directory, saving off):
- `the_check_before_every_request_compacts_at_170800_on_a_204800_window`: a 3-request turn
  (TodoRead, TodoRead, answer), no --max-tokens, server window 204,800; the second answer's usage
  200,000 + 100 gives one line (count = usage + the estimate of what follows it); usage set to
  170,800 - estimate - 1 gives none, to 170,800 - estimate gives exactly `holds 170800 tokens
  ... threshold of 170800 for a window of 204800`; every turn completes with 3 requests.
- `the_context_window_option_moves_the_threshold_the_sidebar_and_the_meter`: parse cases ("0",
  "+5", "8k" refused with t2's text; "8192"; variable 4096; flag 9000 over the variable; bad
  variable prefixed); option 180,000 -> threshold 146,000: the usage at 146,000 compacts with it
  and not without; meter `18K (9%)` -> `18K (10%)`; painted sidebar row `180K tokens`.
- `an_overflowing_request_fails_the_turn_with_the_originals_text`: llama.cpp's 400 body ->
  `TurnEnd::Failed("Model request exceeded the provider context window.")`, 1 request, the
  reactive line, the reply's phase Failed with that text; a 400 "bad things" keeps its text.
- `compact_commands_draw_the_separator_row_and_say_they_are_not_built`: "/compactx" and "hello"
  are no command; "  /Compress keep it short " -> items [Compaction failed (command `/compact keep
  it short`, reason, trigger manual, `local-compact-N`), error Notice]; not in the history; retry
  command; painted at 85 columns without sidebar (transcript text 80): the failed row
  `... Context compression failed | Ctrl-R to retry /compact keep it short ...` and t2's pinned
  completed row (27 dashes, " Context compressed ", 27 dashes).
Control: with the due branch of `check_context` and the overflow arm disabled, 3 of the 4 fail
(the command test is independent); restored 4/4.
chat_view tests: the command list's "/c" expectations updated for /compact and /compress.

Counts: `-p polybius` lib 107, agent_loop 49, approval 23, bash_tool 19, file_tools 3,
home_file 3, tools 3: all passed. `-p zc-tui app_compact_timeline` 4 passed. `clippy-mine -p
polybius` and `-p zc-tui` 0 findings, `fmt-mine` clean, 0 non-ASCII characters in the 7 touched
files.

Deviations (with reason):
- The not-built line is the screen's own text (nothing to port: the original has the call).
- A queued `/compact` has no session-input ledger row (it is a command; part B decides the
  row of its command turn).
- A reopened session restores no answer usage: until its first answer the check estimates
  (the original reads the persisted usage of the newest assistant message).
- `attempt`/`maxAttempts` of a timeline entry are whole counts (app_model's type).
- The separator row is sized to the transcript's text width (the original passes the
  terminal width to a box with one cell of padding on each side).

Not verified: the App paths without a terminal test (queueing a `/compact` behind a running
turn, Ctrl-R, the prefix built for `compact_command`): built, compiled, not run.

### R23b part B (coordinator's order 13:12, before BRIEF-14): DONE

Tests (agent_loop `mod compaction`, 4 -> 7; the real turn loop, scripted endpoint with two
queues: `Routed` sends a request whose body holds the compaction prompt's first words to the
summary queue; scratch directory, scratch database where saved):
- `the_check_before_every_request_compacts_at_170800_on_a_204800_window`: usage 200,100 -> the
  check before the 3rd request compacts mid-turn (1 summary request); the 3rd request = system,
  summary (lane t2's pinned text), the kept round (TodoRead call + result), no `go`; entry
  completed/auto with history. Threshold by bisection over 169,800..170,800: smallest compacting
  usage = 170,800 - estimate, estimate in 1..999; one less does not compact.
- `the_context_window_option_...`: 150,010 compacts with `--context-window 180000`, not without.
- `an_overflowing_request_compacts_and_goes_again_once`: after two turns llama.cpp's 400 ->
  statuses started, completed, completed(+history); the same step's request again starts at
  the summary; answered (4 turn requests, 1 summary). Second overflow -> Failed(original's
  text). A 400 "bad things" keeps its text, 0 summary requests.
- `a_manual_compact_is_saved_and_a_reopened_session_starts_at_its_summary`: saved session;
  `/compact focus on files` -> "Compacted" notice, entry completed/manual with the command; next
  request = system, summary, ..., `user:next` (no earlier prompt or answer); store: 1 compaction
  with summary; reopened: `history_messages()` EQUAL to the live one; painted transcript shows
  the turn before the boundary and `Context compressed`.
- `an_automatic_compaction_before_a_turn_and_three_failed_attempts`: 200,010 in turn 2 ->
  turn 3's first request compacts (pre_request), ends with `user:next`; meter 302 after the
  answer. Summary server 500: statuses (started 1/3, retrying 2/3, retrying 3/3, failed 3/3),
  the turn answers with the old history, `consecutive_failures() == 1`, Ctrl-R command
  `/compact`.
- `escape_during_a_compaction_interrupts_its_row_and_the_turn`: cancel at the summary request
  -> TurnEnd::Stopped, entry interrupted/reactive, reply Stopped, 0 failures, saved reply error
  `Turn was cancelled.`.
- `a_failed_compact_command_draws_its_separator_row_and_ctrl_r_sends_it_again`: 500 ->
  TurnEnd::Failed(reason), items [.., Compaction failed (command `/compact keep it short`,
  reason, manual), error Notice `Compact failed`], history unchanged; painted rows as before.
Control: with `turn_request`'s compacted branch disabled, 3 of 7 fail (the in-turn ones); restored.
Counts: `-p polybius` lib 113, agent_loop 52, approval 23, bash_tool 20, file_tools 3, home_file
3, tools 3: all passed. clippy-mine polybius 0 findings, fmt-mine clean, 0 non-ASCII in 12
touched files.

Decisions and deviations:
- A compacted history that ends with reminders after a kept prompt (pre-request compaction)
  is sent with those reminders before the prompt (`chat_parts::project_compacted_history`, the
  request projection's `reorderAttachmentLikeEntries` rule the screen already follows); NOT
  pinned on the original.
- The reminder rules after a compaction read only what follows the boundary (the summary and
  the kept round are not counted as history entries).
- No approved-plan-file reminder after a compaction (the screen keeps no approved plan file).
- A resumed child's prefix for a compaction = its leading system messages (its saved
  conversation does not record where its prefix ended).
- `/compact` without a selected model answers `COMPACT_NEEDS_A_MODEL` (the screen's own text).
- The command's answer line (`Compacted`, the skip text, `Compact failed`) is a notice row.
- `LOCAL_COMPACT_OPERATION_PREFIX` made public in zc-tui app_compact_timeline.rs.
Not verified: the App paths (spawned command turn, Escape on it, queue after it, Ctrl-R) were
built and compiled, not run in a terminal test; no live model.

Code:
- `chat_parts::CompactionEntry { timeline, history, tokens }`; `PartKind::Compaction`,
  `PartChange::Compaction` (upsert: same operation id, or a running local entry replaced by a
  runtime one); `PartList::after_compaction()`; `model_messages` = compacted history + the
  parts after it; `reminder_entries` only after it.
- `Item::Compaction(Box<CompactionEntry>)`; `history_messages` restarts at a completed entry
  (item or reply part); `restore(items, compactions, row)` draws saved entries before
  `items[item_index]`, the last with a summary is the history boundary; `is_streaming` also
  while a `/compact` command runs (`is_compacting`); `post_compact_tokens` = meter until the
  next usage; `NetEvent::Compaction(CompactionEvent::{Progress, Ended})`.
- chat_agent: `compact(CompactCall { spec, trigger, history, phase, overflow, rows, progress })
  -> CompactOutcome::{Compacted, Failed, Cancelled}` (ONE `chat_compact::compact` call);
  `turn_request`, `check_context -> ContextCheck`, `context_overflow` (reactive, then the same
  request once more; a second overflow: MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE);
  `run_compact_command` / `spawn_compact_command` (rows: compact_command, compact_command_failed,
  turn_ended); `COMPACT_FAILED_ANSWER`.
- `ChatTools::set_prefix_len/prefix_len` (NOT a TurnSpec field: tests/bash_tool.rs is lane
  t2's and builds a TurnSpec literal). `ChatSession::compacted(listing)`.
- chat.rs: `begin_compact_command(line, chat, prefix) -> Option<CompactCommand>`, App
  `run_compact` spawns; `COMPACT_NEEDS_A_MODEL`. The not-built line and its texts are gone.

### "Always allow in this project" survives a restart (coordinator 13:20, lane t2's R21): DONE

- `ChatSession::load_project_rules()` (the store's `project_rules(working_directory)` replace the
  session's `project_permission`; called in `with_store` and at the end of `reset`, so at start
  and on `/new`, `/resume`, `/fork`), `store_project_grant(tool)` (`allow_tool_in_project`; a
  failed write is the store notice), `project_tool_grants()`, `remove_project_grant(tool) ->
  Result<bool, String>` (`remove_tool_from_project` + the run's rules).
- chat_approval.rs: after "Always allow in this project" applies its updates (lock released),
  every whole-tool Allow rule is stored for the project. The dangerous-command rule is the
  gate's and applies to stored rules as to the run's. A child shares the parent's rules (Arc).
- `/permissions` (list) and `/permissions remove TOOL`: the screen's OWN command (the
  original's TUI has none: its slash commands are /agent, /compact, /effort, /item, /mode,
  /model, /variant). `chat::permissions_command(argument, session) -> String`; texts: "No tool
  is allowed in this project without asking.", "Allowed in this project without asking
  (dangerous commands still ask): Bash. /permissions remove <tool> takes one back." (+ " Saving
  is off: grants last for this run only." without a store), "Removed Bash: it asks again in this
  project.", "Bash is not allowed in this project.", usage line. In COMMANDS (18) and `/help`
  (its name column now fits `/permissions`; the command list's column too: chat_view test
  expectation for `/clear` updated from 11 to 14 columns).
- Test approval.rs `always_allow_in_this_project_survives_a_restart_and_can_be_taken_back`
  (scratch db and two scratch project directories; the real turn loop with the screen prompter):
  grant in session 1; session 2 on the same db and directory runs `echo two` without a panel,
  `rm -rf one.txt` still asks (denied, file kept); another directory asks; remove -> asks again
  in session 2 and in a fresh session 3; saving off: grant lasts for the run, nothing stored.
  Control: without the load in `with_store` the test fails; restored, 24/24 approval tests pass.
- Not done: the panel's grant row does not say "for this run" when saving is off
  (`tool_wide_scope_row` takes only the tool name; changing it needs the session).

Final counts after both pieces (2026-12-01): `-p polybius` lib 113, agent_loop 52, approval 24,
bash_tool 20, file_tools 3, home_file 3, tools 3 = 218 passed, 0 failed; `-p zc-tui
app_compact_timeline` 4 passed; clippy-mine polybius and zc-tui 0 findings; fmt-mine clean.
NEXT: BRIEF-14 (result fields) after the coordinator's answer; its facts are below.

### Part 2: R17b and R20 item 8 (NOT STARTED: stopped at the end of part 1 on context)

The facts and the plan are in BRIEF-12 part 2 below; nothing of it was changed or begun.

BRIEF-14 (same work) was begun 2026-12-01 and PAUSED by the coordinator's order (R23b part B
first). Facts read so far, no code written:
- read-file-state-metadata.ts: only Read builds metadata in `createReadFileStateMetadata`
  (output type text or file_unchanged; key = `createReadFileStateKey(filePath, offset ?? 1,
  limit)`); `createReadFileStateMetadataFromEntry` returns nothing when the entry lacks
  mtimeMs, sizeBytes or revisionId; key order schemaVersion, tool, path, content, offset?, limit?,
  isPartialView, readAtMs, revisionId, mtimeMs, sizeBytes. `isPersistedReadFileStateTool`
  omits FillWorkflowHole (the original's own gap: parse refuses it).
- read-file-state-hydrator.ts: clears the map; active messages; assistant parts deduped by
  part id; completed tool parts: Read needs a full window in its INPUT and in the metadata
  (offset <= 1, no limit; a range read counts skippedRangeReadCount); Write/Edit/workflow
  tools need metadata.tool == part tool; all set key `(path, 1, none)`, offset/limit none.
  The staleness check is not in the hydrator: it is the handlers' stale guard (mtime/revision).
- call-runner.ts 475-643: `recordReadFileStateMetadata` closure in the context; serialization
  = `serializeOutput` then `appendHookAdditionalContexts` (no hooks on the screen); result
  carries `readFileStateMetadata` only when recorded.
- result-serialization.ts: default budget 100,000/100,000 truncate head; empty content
  (`isEmptyModelContent` uses trim) -> `(<tool> completed with no output)` (the screen today
  tests `is_empty`, not trim); artifact strategy without an artifact store falls to the
  truncation path with the suffix `\n\n[Tool output truncated by resultBudget: ...]`
  (`fitContentWithSuffix`, `fitStringToBytes` by code point). Screen tools with artifact
  budgets: Bash (30,000 tail), Glob, Grep, Agent, WebFetch.
- Rust: result_serialization.rs, result_content_projection.rs, call_runner.rs,
  read_file_state_metadata.rs, read_file_state_hydrator.rs are one-line skeletons (all t3's).
  Lane t2's pinned part metadata: chat_store test `result_fields_are_saved_and_restored_as_the_original`.

Plan fixed 2026-12-01 (BRIEF-14 resumed, paused again for R27; still no code for it):
- Recorder: a field `record_read_file_state_metadata: Option<Arc<dyn Fn(Persisted..) + Send +
  Sync>>` on `ToolExecutionContext` (types.rs), `None` in `new` (every construction in the
  workspace goes through `new`; only types.rs has the literal). read.rs: both returns (cached
  `file_unchanged` and text) call `create_read_file_state_metadata` with the RAW input's
  offset/limit (`numberField`), key `(output.filePath, offset ?? 1, limit)`, completed_at = now;
  write.rs/edit.rs: `update_read_file_state_after_*` return the entry, then
  `create_read_file_state_metadata_from_entry(entry.read_at, entry, Write|Edit)`.
- Do NOT add fields to `ToolExecutionResult` (lane t2's code builds it by literal): the fields go
  into `chat_tools::ToolOutcome` (serialization, display, read_file_state, perf).
- Numbers in the metadata: `zc_json::number::canonical(f64)` (whole ms print as integers).
- Serialization: `entry.declaration.result_budget` (required in Rust); the screen has NO
  artifact store (zc-adapters `NodeToolArtifactStore` exists, lane t2's), so the artifact strategy
  takes the truncation path with the suffix; `ToolEntry` has `max_model_chars` but no
  `resultArtifactContentType`/`formatPersistedModelContent`. Model text = serialization's
  content (`isEmptyModelContent` trims with the JS whitespace set).
- Hydrator boundary: `LoadedSession::read_file_states()` reads ALL items; the hydrator must take
  only `items[c.item_index..]` of the last `compactions` entry with a `summary`
  (`activeSessionMessages(.., includeCompactPreservedSegment: false)`: kept items excluded).
- Edit's stale guard (edit.rs ~468-540) already compares mtime (whole ms), size and revision of
  `find_editable_read_file_state`: the hydrator only has to restore entries with them.

## BRIEF-12 (2026-12-01): checkpoints, /rewind and /fork on the screen; result fields

### Part 1: R22 and the R21 calls (DONE)

Tests (7 new; agent_loop 38 -> 45; every database, snapshot and workspace beside the test
executable under `checkpoint_scratch/` or `session_scratch/`; the real turn loop, scripted model):
- `sessions::checkpoints::a_write_is_checkpointed_listed_and_rewound_and_the_model_reads_the_notice`:
  one checkpoint after a Write (preview = the prompt, 1 file, 1 snapshot); bare `/rewind` and
  `/fork` lists; `/rewind status` (t2 probe C3 text); `/rewind checkpoint_nope` (C6); `/rewind
  latest` removes the created file (C4 text); the next request carries the 9-line rewind notice
  between the last answer and the prompt (P4); a reopened session sends the same history and
  reminder history.
- `..::a_file_changed_after_its_checkpoint_is_refused_and_left_as_it_is`: `restored 0 files.
  Refused <path>: the file changed after the checkpoint.`, file untouched; `/fork` refuses it too.
- `..::fork_switches_to_a_new_session_whose_next_request_carries_the_copied_conversation`: two
  Write turns, `/fork latest`: answer + `Switched to forked session <id>.`, the screen's session
  is the fork (parent id = the old one), the checkpoint's file deleted, the earlier file kept;
  the fork's next request carries turn 1 whole and turn 2's prompt, not turn 2's answer.
- `..::without_saving_there_is_no_rewind_and_no_fork_and_message_rewinds_are_named`: four
  commands answer CHECKPOINTS_NEED_SAVE; a message rewind answers MESSAGE_REWIND_NOT_PORTED;
  empty list text; 12 `parseRewindCommand` cases.
- `subagents::background::messages::a_subagents_write_is_checkpointed_in_its_own_session`: the
  child has the 1 checkpoint (preview = its prompt), the parent none (`No workspace checkpoint is
  available yet.`), snapshots 1 / 0; threads proven ended.
- `subagents::background::responses::a_saved_parents_mid_turn_response_is_saved_with_its_ids_and_reopened`
  and `..::a_saved_parents_idle_response_is_its_turns_input_and_reopened`: one saved
  `subagent_message` row each with `subagent_reply_steer` / `subagent_reply` and all six ids;
  the reopened parent sends the same history (the idle one restored as the hidden response item).
Controls: with the checkpoint call, the idle save, the notice injection and the steer restore
disabled, 6 of the 7 fail (the parse/no-save test is independent); with only the notice
injection disabled, the rewind test fails at the P4 assertion. Restored: 45/45 pass.

Counts: `-p polybius` lib 100, agent_loop 45, approval 23, bash_tool 19, file_tools 3,
home_file 3, tools 3: all passed. `clippy-mine -p polybius` 0 findings, `fmt-mine` clean, 0
non-ASCII characters in the 8 touched files.

Deviations (with reason):
- `/rewind` and `/fork` while a turn runs answer CHECKPOINTS_WAIT_FOR_TURN (the original's
  terminal interface queues the line as input of the running turn; a file restore under a
  running turn is unsafe).
- Conversation rewinds (`/rewind <scope> <message id>`, `/rewind cascade ...`) are not ported
  (lane t2's store has no message rewind); they answer MESSAGE_REWIND_NOT_PORTED.
- The lists are notices (no selection panel), as `/resume`.
- D9.3 (coordinator): a file changed after its checkpoint is refused, the original overwrites.
- `/rewind fork [<id>]` runs the store's fork inside a control turn and stays (the original's
  runtime path, no switch); `/fork <id>` switches (`forkApp`).
- The rewind notice is read back from the store after the rewind (`store.load`, newest `rewind`
  reminder) because `TurnRecorder::rewind` returns only the answer.
- Forks are not in `/resume`'s list (lane t2's `list_sessions` asks for roots only); not mine.

### Part 2: R17b and R20 item 8 (NOT STARTED: stopped on context; R23 written for Bash perf)

Facts for whoever takes it (all files named are lane t3's unless said):
- In the original the fields come from the call runner, not the handlers: call-runner.ts ~475-635
  sets `serialization` (result-serialization.ts, 389 lines; every successful result), `display`
  (the handler's), `performance` (telemetry; Bash = lane t2, R23) and `readFileStateMetadata`
  (handlers call `context.recordReadFileStateMetadata(metadata)`; tool/read-file-state-metadata.ts,
  161 lines). Resume: runtime/methods/resume.ts:142 `hydrateReadFileStateFromSession`
  (agent/read-file-state-hydrator.ts, 200 lines: the staleness check).
- Port state: `zc-core/src/tool/read_file_state_metadata.rs`, `zc-core/src/agent/
  read_file_state_hydrator.rs`, `zc-core/src/tool/executor/result_serialization.rs` and
  `call_runner.rs` are one-line skeletons; the screen's call path (`chat_tools::execute`) builds
  results itself. So part 2 = port the metadata builder and the hydrator, a recording hook in
  `ToolExecutionContext` (tool/types.rs) called by read.rs / write.rs / edit.rs, the
  serialization object for the screen's results, `ToolOutcome` fields, `tool_settled_with` in
  the turn loop, `loaded.read_file_states()` into the session's read state on reopen through the
  hydrator; probe the diff of a restored Write/Edit row (lane t2: only MCP results carry
  `display`). Estimated 750 to 1,100 lines of TypeScript to read.

Pinned by lanes/t3/checkpoint_screen_probe.ts (run with HOME=lanes/t3/scratch/checkpoint-home and
the sea_stub preload; printout lanes/t3/scratch/checkpoint-out/1796139758761.txt, masked):
- P1: a subagent's Write leaves its checkpoint in the CHILD session (task `subagent_child`, 1
  entry, its own artifact directory); the parent lists none and its status answers `No workspace
  checkpoint is available yet.` (subagent.ts builds the child runtime with the parent's
  artifactStore and the child's session id; tools.ts `emitFileMutationCheckpoint` uses
  `this.sessionId`).
- P4: after `/rewind latest` the next request carries the rewind notice as a `<system-reminder>`
  user message after the previous turn's last assistant message and before the new prompt.
- P6/P7 inconclusive: in this harness a reopened session (also the parent itself, control P7)
  sends no history, so the fork's first request could not be pinned on the original.

Code: chat_agent.rs (checkpoint after each executed call's `tool_settled`; subagent responses
saved with `subagent_message`, mid-turn and idle), chat_subagent.rs (`SubagentResponse` = block +
ids in the queue, `take_delivered`), chat_state.rs (restore of saved responses,
`Conversation::model_notice`), chat.rs (`checkpoint_command`, `checkpoint_list_text`,
`parse_rewind_args`, three screen texts), chat_view.rs (`/rewind`, `/fork` in COMMANDS).

## BRIEF-11 (2026-12-01): the remaining database calls of the screen

### Part 1: R20 items 4 to 7 and 9 (DONE; part 2 NOT STARTED, stopped on context)

Tests (agent_loop.rs, scratch databases, the real turn loop with scripted models; 5 new):
- `notices::an_idle_notice_of_a_saved_session_is_admitted_and_promoted`: a background Bash ends
  while idle; one ledger row `backgroundNotification|queue|admitted` with `taskId` and
  `originMeta` `{"backgroundSource":"bash","title":"Wait for go","workId":"<task id>"}`, after
  the idle notice turn `promoted` and the promoted message's `metadata.originMeta` equal to it.
- `subagents::background::messages::a_child_of_a_saved_session_is_saved_and_messaged_after_a_reopen`:
  a foreground Agent call in a saved session: `child_sessions(parent)` = 1 row (the child id,
  title `Say one.`), the child's messages assistant/user/assistant all `zcode-general-purpose`,
  one `model_usage` row `subagent|subagent_child|completed`; a SECOND session object (empty task
  registry) reopens the parent, SendMessage to the ended child answers the original's
  `was stopped (completed); resumed it in the background` text, the resumed child's request is
  the first child request + `one` + `Say two.` (byte-equal prefix), its notice carries
  `<result>two</result>`, its task ends completed with description `Next`, `load_child` gives
  both prompts; child threads proven ended (`wait_for_threads`).
- `sessions::the_first_prompt_of_a_saved_session_gets_a_generated_title`: the title request goes
  to the turn's transport (TitleTransport::Turn) with messages `[system
  SESSION_TITLE_SYSTEM_PROMPT, user <prompt>]`, no `tools`, `max_tokens` 5000, model `m`;
  `list_sessions` and `session_list_text` give `Probe generated title`; the second prompt, a
  prompt of 8 code points and a session with titles off ask nothing; title threads proven ended
  (`SessionTitles::wait`).
- `sessions::a_queued_prompt_is_admitted_and_promoted_with_its_turns_message`: queued from inside
  the running turn: ticket `pending_turn_<uuid>_1`; after the next turn one row
  `sendText|queue|promoted` whose promoted message is the user message with text `second
  prompt`; Restore after Stopped / Failed: `cancelled|turn_cancelled`, `cancelled|turn_failed`;
  saving off: no ticket.
- `sessions::the_project_starts_in_its_last_chosen_mode`: rows and start modes as the probe
  (below), `--mode build`, `POLYBIUS_MODE=plan`, `--yolo` win and are not stored; the yolo
  switch stored as `guarded`; no store: build.
Control: with the notice admission and the prompt promotion disabled, the notice and the queue
tests fail (2 of 2), restored they pass.

Counts (HEAD 48338f3 + this part, uncommitted): `-p polybius` lib 100 (lane t2's committed
test count; no lib test of mine added), agent_loop 38 (33 + 5), approval 23, bash_tool 19,
file_tools 3, home_file 3, tools 3: all passed, 0 failed. `clippy-mine -p polybius` 0
findings; `fmt-mine` clean; 0 non-ASCII characters in the 8 touched files. zc-core unchanged.

Deviations (with reason):
- SendMessage to an agent the run's task registry does not know, in a saved parent: resumed from
  the store (the brief's order). The original's registry lives as long as its runtime, so a
  reopened parent there answers `No active local_agent task found for target <id>.`
  (runner.ts `sendMessageToLocalAgent`); the store is read only for a terminal resume within the
  run (`resumeFromStore`). The resumed task's description is the summary, else the child
  session's title; its old status comes from the session's last outcome (error = failed,
  interrupted = cancelled, else completed).
- Titles are off for `ChatSession::new` (every test) and on for the screen; the title thread is
  not awaited at exit (the original does not await it either).
- The project mode is saved after the user's switches only (Shift+Tab, `/mode`, F5, `/yolo`),
  not after EnterPlanMode / ExitPlanMode calls (the original saves in `setMode` only; the tools go
  through the runtime's mode port). The stored value is the permission mode: entering plan
  stores the mode under it, so a project never starts in plan unless `--mode plan` or another
  client stored `plan` (the brief's "save plan, starts in plan" test was replaced by the probe's
  facts). `--yolo` at start is configuration and not stored; F5 and `/yolo` store `guarded`.
- A queued prompt is admitted only once the running turn's recorder exists (a prompt queued in
  the first milliseconds of a turn, before its thread made the recorder, names the previous
  turn, or gets no row in a run's first turn and is saved as a plain prompt); the running turn
  id is kept after the turn ends.
- A child session's own command ports get no notice admission (the original's child runtime
  would admit its notices to the child's ledger; not asked, not pinned).
- A failed `begin_child_session` write becomes the parent's store notice.

Not verified: a live model run; the screen's own key paths (F5, Shift+Tab, `/yolo`, Enter while a
turn runs) are covered only through the public functions they call (`mode_command`,
`remember_project_mode`, `queue_prompt`, `queue_step`); a title request against a real
llama.cpp server (non-streamed completion with a system message).

Part 2 (R17b, R20 item 8) NOT STARTED. Facts for whoever takes it: `ToolExecutionResult {`
literals: zc-core tool/executor/turn_control.rs 11, tool/types.rs 1, polybius chat_tools.rs 4
(lane t3), chat_store.rs 12 (lane t2): adding the four fields breaks lane t2's file unless the
struct gets a Default derive and lane t2 writes `..` (request needed), or the fields travel in
`chat_tools::ToolOutcome` beside the result.

Code (all compiled, `./x mine -p polybius` 0 diagnostics; existing polybius tests all pass):
- Notice ledger (item 4): `ChatSession::admit_notices` (private) sets
  `exec.set_background_task_notice_admission(store.notice_admission(session_id))` in
  `with_store`, `with_exec_options`, `reset` (`/new`) and `reopen` (resume).
- Generated title (item 5): `chat_agent::ask_title` (one `generate_text` at the endpoint, system
  + user messages with their roles, no tools, max tokens min(5000, --max-tokens), no retry,
  `with_deadline(timeout_ms)`); `Saver::start_title` after the prompt row spawns
  `polybius-session-title` running `store.generate_session_title`; the thread is kept in
  `ChatSession::titles` (`SessionTitles::wait(timeout)`). Titles are OFF unless
  `ChatSession::with_titles(TitleTransport::Turn | Fetch(..))`; the screen turns them on
  (`Turn`). Nothing drawn: the original's TUI shows a session title nowhere but its session list
  (`/resume` lists `list_sessions`, which carries the generated title).
- Child sessions (item 6): `ChatSession::child` carries the parent's store (todos through the
  store port); `run_child` calls `begin_child_session(child facts, request.session_id,
  "zcode-<agent_type>", prompt)` before the child's turn; the turn loop's `Saver` records the
  child's turns. SendMessage to an id the run's registry does not know:
  `ScreenSubagentPort::resume_saved_child` (`load_child`, agent type from the saved agent name,
  conversation = child prefix + restored history, background resume as for an ended child of
  this run). `Conversation::reminder_entries` (chat_state.rs) now serves `reopen_session` too.
- Project mode (item 7): `ChatOptions::mode_given` (`--mode`, `POLYBIUS_MODE`);
  `chat::apply_start_mode` (project mode unless a mode or `--yolo` was given);
  `ChatSession::remember_project_mode` after Shift+Tab, `/mode`, F5, `/yolo`.
  Pinned by lanes/t3/project_mode_probe.ts (run with HOME=lanes/t3/scratch/mode-home and the
  sea_stub preload): the stored value is the permission mode (`runtime.getMode()`), entering plan
  stores the mode under it (`set.plan` from build -> `{"mode":"build"}`, from guarded ->
  `{"mode":"guarded"}`), a second app starts in the stored mode with plan off, `--mode build`
  wins and leaves the row unchanged.
- Queued prompts (item 9): `chat::queue_prompt` / `chat::queue_step` with the ledger tickets
  (`ChatSession::admit_queued_prompt`, `promote_next_prompt`, `take_next_prompt`,
  `settle_queued_prompt`; the running turn's id is set by the Saver). A Start promotes, a Restore
  settles `turn_cancelled` (stopped) or `turn_failed` (failed).

## BRIEF-10 (2026-12-01): RespondToCoordinator, then the database calls of the screen

### Part 1: RespondToCoordinator (DONE)

What the screen does now: every subagent (general-purpose, Explore, a profile with a narrowed
tool list) is offered RespondToCoordinator, after Write and before ReadSessionContext (the
original's registration order after SendMessage); the parent is not. The child reads `Response
response_<uuid> was queued for the coordinator. Continue the current task unless the coordinator
explicitly changed or ended it.` The response goes into the parent session's queue as the
`<subagent-message>` block (values XML-escaped):
- while a parent turn runs (a foreground child always; a background child during a later parent
  turn): the parent's next request carries it as its own user message `<system-reminder>\n` +
  `format_incoming_message(block, SubagentReplySteer)` + `\n</system-reminder>` after the step's
  tool results (the Agent result for a foreground child), before task notices;
- while no turn runs: the screen wakes (`NetEvent::TaskNotice`), and the idle delivery opens a
  turn whose last message is the plain user message `format_incoming_message(block,
  SubagentReply)` (not drawn, model-only); one turn per response; responses before notices, so a
  background child's response turn comes before its completion notice turn.
Each response is handed out once. A child's calls run in the subagent scope (`runtime_scope`
subagent: as in the original, a child's Bash `cd` no longer moves the child's directory).

Code:
- zc-core (whole ports): tool/handlers/respond_to_coordinator.rs (entry, handler with the
  original's configuration refusal, formatter), subagent/coordinator_response.rs
  (`create_coordinator_response_port`, `EnqueueSubagentMessageInput`); part:
  runtime/methods/subagent_messages.rs (`format_subagent_message`; enqueue and persist are the
  screen's queue and lane t2's store). tool/types.rs: `ToolExecutionContext::
  coordinator_response_port`.
- polybius: chat_subagent.rs `SubagentMessages` (push + wake, `take_all`, `take_first`), the
  port bound in `run_child`, `child_tool_names` appends RespondToCoordinator
  (`appendChildControlTool`); chat_session.rs field `subagent_messages`; chat_tools.rs entry after
  SendMessage, `set_coordinator_response_port` (offers it, sets port + subagent scope on calls;
  without the port neither offered nor found); chat_parts.rs `SUBAGENT_MESSAGE_SOURCE`
  (`legacy_synthetic` for the reminder rules); chat_agent.rs mid-turn drain, `TurnInput::
  SubagentMessage`, `run_subagent_message_turn` / `spawn_subagent_message_turn`; chat_state.rs
  `Item::SubagentMessage`, `begin_subagent_message_turn`; chat.rs `install_notice_wake` also
  wakes for responses, `begin_idle_subagent_message_turn`, `deliver_notices` (responses first).

Probes: lanes/t3/respond_probe.ts (live runs F and B, see BRIEF-9 part 2 below);
lanes/t3/respond_texts_probe.ts (`./x js lanes/t3/respond_texts_probe.ts`: formatter forms,
the three refusals, the port's results, the allowlists of Explore / narrowed / main,
formatSubagentMessage).

Tests: zc-core 4 new (respond_to_coordinator 2, coordinator_response 1, subagent_messages 1).
polybius: lib unit test `a_childs_tools_drop_the_subagent_and_plan_tools` updated (three lists
end with RespondToCoordinator); agent_loop `subagents::background::responses` 2 new on the real
loop with the scripted model, scratch sessions, child threads proven ended
(`wait_for_threads`): `a_foreground_childs_response_follows_the_agent_result_in_the_parents_
next_request` (offered order, definition equal to the probe's, child's result text, the
parent's reminder after the Agent result, nothing left for the idle delivery, no approval asked
in Build mode), `a_background_childs_response_while_the_parent_is_idle_starts_a_turn_by_itself`
(the plain message after `parent 2`, not drawn, then the notice turn with one tool use, each once).
Control: with the mid-turn drain disabled the foreground test fails (run, then reverted).

Counts: `-p zc-core` all passed (186 = 182 + 4; filtered run of the 4 new ones: 4 passed);
`-p polybius`: lib 94, agent_loop 30, approval 23, bash_tool 19, file_tools 3, home_file 3,
tools 3, all passed, 0 failed. Clippy (`clippy-mine` zc-core and polybius) 0 findings;
`fmt-mine` clean; no non-ASCII character in the 14 touched files.

Deviations:
- The original drains responses and task notices from one queue in the order they came; the
  screen has two queues (notices are lane t2's) and puts responses first, both mid-turn and idle.
  Different only when a notice was queued before a response for the same request.
- No stale-branch drop (`enqueueSubagentMessage` compares branch generations): the screen has no
  branches; a response that comes after `/new` reaches the new conversation, as notices do.
- A response is not saved (lane t2's recorder writes nothing for it): REQUESTS.md R21.
- A response queued before a parent turn's first request waits for that turn's second request
  or the idle delivery after it (the original would run the response's own turn first).

Not verified: a live model run; a response from a background child while a parent turn runs
(same drain as the foreground case, untested); a failing queue (the screen's never refuses).

### Part 2: R20, the part that exists (DONE)

All functions used are in the committed store (HEAD; `git show HEAD:crates/polybius/src/
chat_store.rs`): `set_tool_metadata`, `model_request_ended` + `UsageEnd`, `tool_permission` +
`ToolPermissionStep`, `record_input_history`, `recall_previous_input_history`.

Usage (R20 item 1): `Saver::new` gives the recorder the offered tools' metadata
(`ChatTools::offered_metadata`); at the stream's FinishStep `model_request_ended(finish, usage,
Completed)` (`Saver::request_ended`); a failed request (stream_text error or an Error part)
`UsageEnd::Failed { error_type: "Error", code: None, message, retryable: None }`; Escape needs
nothing (the store's `turn_ended(Interrupted)`). Permission steps: `ChatTools::execute` returns
them in `ToolOutcome::permission` (gate Ask: `Requested`, then `Resolved { allowed }`, then
`Denied` when not allowed; a gate Deny: `Denied`; a gate Allow: none); the turn loop writes them
after the call ran and before `tool_settled` (same order of recorder calls as the original's
events; the intermediate upserts get the time of writing, the settled row overwrites them).

Input history (R20 item 2): `chat::InputHistory` (public, testable) replaces the screen's own
list. With a store (saving on) Up/Down walk only the store, as the original's `useInputHistory`
walks only `recallPreviousInputHistory(skip)`: Up = skip `index`, then index + 1 (nothing found:
the box keeps its text); Down = the draft at index <= 1, else index - 1 and skip index - 1. Per
project (the store's `project_id_from_directory` of the session's working directory: a slug cut
at 80 UTF-16 units, so two long paths with the same first 80 slug characters share a history, as
in the original), newest first, across sessions and runs. Saving off: the run's own inputs, same
walk. Recorded: a prompt that starts a turn (`Prompt`), one queued behind a running turn
(`SteeredInput`), a typed slash command (`SlashCommand`) unless it is `/login` with
`bigmodel-coding-plan-api-key` or `zai-coding-plan-api-key` among its arguments
(`chat::records_slash_command`, command-center/history.ts). An edit of the box ends the walk (the
screen's existing rule).

Delete (R20 item 3): nothing built. The original's terminal interface has no delete command
(`grep deleteSession|/delete|name: "delete"` over cli/src and tui/src: 0 matches); its
`deleteSession` is the protocol server's only.

Tests (agent_loop `sessions`, scratch database beside the test executable):
`a_turns_usage_rows_are_written_as_the_original` (a TodoWrite turn: 2 `model_usage` rows
main_turn completed with finish, call count, tokens 100/20 and 120/5 and the prompt as parent; 1
`tool_usage` row completed, approval none, TodoWrite's own scope/read-only/destructive; 1
`turn_usage` row completed, 2 requests, 1 call, 0 errors, 220/25 tokens; columns as lane t2's
pinned `the_usage_tables_are_written_as_the_original`; the first request's `completed_at` <=
the tool row's `completed_at`), `an_asked_call_reports_its_permission_steps` (Write in Build
mode without a prompter: Requested, Resolved false, Denied, no file written; TodoWrite: none),
`the_input_history_is_recalled_across_a_restart_newest_first` (a second `ScreenStore` on the same
file recalls `/mode plan`, `queued prompt`, `first prompt`, then nothing; Down back to the draft;
another project's input not recalled; a new input restarts the walk; saving off: the run's own).
Control: with `request_ended` skipped the usage test fails 3 of 3 runs (`before` 0), with it it
passes 3 of 3 (measured row times of one run: request 383 to 393 ms, tool row 390 to 396 ms; the
tool row's `started_at` is when its call streamed in, not the handler start).

Counts after part 2: `-p polybius` lib 97 (the 3 over part 1 are lane t2's uncommitted
chat_store tests), agent_loop 33 (30 + 3), approval 23, bash_tool 19, file_tools 3, home_file 3,
tools 3: all passed, 0 failed. `-p zc-core` 186 passed (measured after part 1; part 2 changed no
zc-core file). agent_loop repeated 5 times and `responses` 10 times: all passed. Clippy
(`clippy-mine` polybius and zc-core) 0 findings; `fmt-mine` clean; no non-ASCII character in
the touched files.

Deviations and limits:
- The Up/Down walk follows the original's hook by reading its source (tui/src/app-input-history.
  ts); it was not run (a React hook, no harness for it here). Its statuses (`restoredPreviousInput`,
  `noPreviousInput`, ...) are not shown.
- A slash command is recorded as the trimmed line the screen reads (the original records its
  prompt input; untested whether that keeps surrounding white space).
- Permission steps are written after the call ran, not at the moment of asking (rows end equal;
  intermediate row times differ).

Not verified: a live run; the rows of an asked and allowed call through the screen's panel
(only the step list is tested); a failed request's `model_usage` row (code path written, no
test with a failing scripted stream).

## BRIEF-9 (2026-12-01): the Agent tool, stage 3 (messages to and from subagents)

### Part 1: SendMessage to a subagent (DONE)

What the screen does now: SendMessage is no longer refused. The screen's subagent port
(`ScreenSubagentPort`, installed on every parent turn that offers Agent) implements
`send_message` as the original runner's `sendMessageToLocalAgent`:
- `to` is a running `local_agent` task: the message goes through the task's message sink into
  the child's running turn. The parent reads `Message msg_<uuid> was sent to its active turn for
  local agent <id>.`; the child's next request carries it as its own user message
  `<system-reminder>\nThe coordinator sent a message while you were working:\n<summary>\n\n
  <message>\n\nAddress this before completing your current task.\n</system-reminder>` after the
  step's tool results (before notices and other reminders). A text-only answer does not end the
  child's turn while a message waits: the turn goes on with one more request that carries it.
  The summary is trimmed (JavaScript white space), a blank one leaves the message alone; nested
  `<system-reminder` / `</system-reminder` tags have their `<` written as `&lt;`.
- A running task without a sink, or whose sink refuses (its turn just ended; the sink tries
  again 20 times 10 ms apart on `no_active_turn`, as the original): queued on the task,
  `Message queued for delivery to <id> at its next tool round.`
- An ended task (completed, failed, killed, ...; foreground or background): the child is
  resumed in the background with its whole earlier conversation (kept for the run of the screen)
  and the message as a plain user message; a new running task under the SendMessage call id with
  the summary as description; output file where the first run's was. The parent reads `Agent
  "<id>" was stopped (<status>); resumed it in the background with your message. You'll be
  notified when it finishes. Output: <file>`; the answer arrives as the usual notice
  (`<tool-use-id>` = the SendMessage call, `Agent general-purpose task "<summary>" completed.`,
  usage of the resumed run only). The sidebar keeps one row per agent (a resumed child's row runs
  again with the new description).
- Refusals with the original's texts: `No active local_agent task found for target <to>.`
  (unknown id, or a task that is no local agent), `SendMessage was aborted for <to>.`,
  `Cannot resume local agent <id>: profile <type> is unavailable.`, `Cannot resume local agent
  <id>: missing child session id.`

Code:
- zc-core (whole ports, pinned): system_reminder/incoming_message.rs (`format_incoming_message`
  for all 7 presentations, `is_mid_turn_input_presentation`); subagent/message_steering.rs
  (`SteerableRuntime`, `SubagentSteerInput`, `create_subagent_message_sink` with the retry,
  `format_subagent_coordinator_message`).
- zc-core (parts, the rest named in the module text): system_reminder/source.rs
  (`sanitize_system_reminder_body`, `wrap_system_reminder`; not the source descriptor table);
  subagent/runner.rs (`create_runtime_task_pending_message`, `create_send_message_success`,
  `create_send_message_failure`, the refusal texts, `task_status_text`; not the runner, which the
  screen does in chat_subagent.rs).
- polybius chat_subagent.rs: `CoordinatorInbox` (open while a child's turn runs; implements
  `SteerableRuntime`; `take`, `hold_open_for_pending`, `close`), `EndedChild` + `BackgroundAgents::
  keep_ended` / `ended_child` (waits while a stopped child's thread unwinds),
  `register_message_sink` (sink on the task + flush of queued messages), `run_child` with
  `ChildLaunch` (resume: carries todos, read state, reminder history; first request = earlier
  conversation + message), `run_in_background` (shared by start and resume), port
  `implements(SendMessage)`, `send_message`, `deliver_to_running`, `resume_in_background`.
- chat_session.rs: field `coordinator_inbox`. chat_agent.rs: the inbox drained before every
  request after the first (source `incoming_message`, before notices); at a text-only answer
  `hold_open_for_pending` continues the turn. chat_parts.rs: `INCOMING_MESSAGE_SOURCE`.
  chat_state.rs: `SubagentChange::Started` for a known id replaces its row.

Probes: lanes/t3/send_message_probe.ts (`HOME=$PWD/lanes/t3/scratch/agent-probe ./x js --preload
./lanes/t3/sea_stub.ts lanes/t3/send_message_probe.ts`; scenarios S steer after a tool call, T
steer at a text-only answer, R resume, U unknown), lanes/t3/message_texts_probe.ts (`./x js
lanes/t3/message_texts_probe.ts`: formatIncomingMessage, the sanitizer, the sink's attempts and
input, the runner's sendMessage on crafted registry tasks).

Tests: zc-core 6 new (incoming_message 1, source 1, message_steering 2, runner 2). agent_loop
`subagents::background::messages` 4 new on the real loop with the scripted model (scratch
session, each proves its child threads ended): `a_message_to_a_running_child_reaches_its_next_
request_after_the_tool_result`, `a_message_waiting_at_a_text_only_answer_continues_the_childs_
turn`, `a_message_to_an_ended_child_resumes_it_with_its_conversation` (the resumed request equals
the first request + the answer + the message), `unknown_targets_unreachable_children_and_
cancelled_calls_answer_as_the_original`. Control: with the inbox's `take` and
`hold_open_for_pending` broken, the two steering tests fail (run, then reverted).

Counts: `-p zc-core` 182 passed, 0 failed. `-p polybius`: agent_loop 28, approval 23, bash_tool
19, file_tools 3, home_file 3, tools 3 passed; lib 84 passed, 1 FAILED:
`chat_store::tests::follow_ups_notices_and_reminders_are_written_as_the_original` (lane t2's
file, which t2 is changing now: its uncommitted diff rewrites the restore of task notices; none
of my files is involved). agent_loop repeated 10 times and the `messages` filter 30 times: all
passed. Clippy (`clippy-mine` polybius and zc-core): 0 findings; `fmt-mine` clean; no non-ASCII
character in the touched files. `~/.zcodium/cli/agents` does not exist after the runs.

Decisions and deviations:
- The screen has no child runtime: the "active turn" is the child's run of `turn_loop`; its
  inbox is open from before its first request until its loop ends (the original's 20 retries on
  `no_active_turn` only matter after the end).
- Ended children are kept in memory for the run of the screen (not from a store); `/new` and
  `/resume` do not clear them (the registry entries that point at them stay too).
- A message taken by a child turn that then ends by Escape or a failure is dropped.

Not verified: a live model run; SendMessage while a resumed child is itself still stopping
(the wait in `ended_child`, untested); a resumed foreground child (same code path as a
background one, untested).

### Part 2: RespondToCoordinator (NOT BUILT; facts pinned, plan below)

Stopped after part 1 because the context had grown large (the brief's rule). No part 2 code is
written. Probe: lanes/t3/respond_probe.ts (`HOME=$PWD/lanes/t3/scratch/agent-probe ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t3/respond_probe.ts`). F: a foreground child responds,
then answers. B: a background child responds after the parent's turn ended.

Facts (pinned):
- The child's definition (`F.child.respondTool`): description `Respond to the coordinator that
  owns this subagent.\n\nUsage:\n- ` + the six `modelInstructions` of
  core/src/tool/handlers/respond-to-coordinator.ts joined with `\n- `; input schema `{"type":
  "object","properties":{"summary":{"type":"string","minLength":1,"maxLength":200,"description":
  "Short summary of the response."},"message":{"type":"string","minLength":1,"maxLength":20000,
  "description":"Response or progress update for the coordinator."}},"required":["summary",
  "message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/
  schema"}`. Offered only to children, right after Write (`F.child.toolNames`: ..., TodoWrite,
  WebFetch, Write, RespondToCoordinator, ReadSessionContext, ...).
- The child reads (`F.child.2.tail`): `Response response_<uuid> was queued for the coordinator.
  Continue the current task unless the coordinator explicitly changed or ended it.` (failure
  form in the handler's `formatRespondToCoordinatorModelContent`).
- The parent's text (runtime/methods/subagent-messages.ts `formatSubagentMessage`, values
  through `escapeXml`): `<subagent-message>\n<agent-id>ID</agent-id>\n<agent-type>general-purpose
  </agent-type>\n<summary>Halfway</summary>\n<message>Found &lt;two&gt; files &amp; more.
  </message>\n</subagent-message>` (no blanks inside the tags; written here across lines).
- While a parent turn runs (`F.parent.2.tail`, foreground child): the parent's next request
  after the Agent result carries a user `<system-reminder>\n` + `format_incoming_message(text,
  SubagentReplySteer)` + `\n</system-reminder>` after the tool result (the PEER guidance with
  the SendMessage reply line).
- While the parent is idle (`B.parent.3.tail`, background child): a parent turn starts by
  itself; its last message is a plain user message (not wrapped) `format_incoming_message(text,
  SubagentReply)`; the child's completion notice comes later in its own notice turn
  (`B.parent.4.tail`, `<tool_uses>1</tool_uses>`).

Plan (all files are lane t3's): zc-core tool/handlers/respond_to_coordinator.rs (entry,
handler: refuses `Coordinator response port is not configured for RespondToCoordinator` unless
`runtime_scope` is subagent and the port is set; formatter); subagent/coordinator_response.rs
(`create_coordinator_response_port`: `response_<uuid>`, enqueue, success/failed texts);
runtime/methods/subagent_messages.rs (`format_subagent_message`); tool/types.rs: a
`coordinator_response_port` field on `ToolExecutionContext`. polybius: chat_tools.rs (the entry
in the child's set after Write, the port and `runtime_scope` on a child's calls); a parent-side
queue of formatted subagent messages on `ChatSession`, drained by `turn_loop` like the
coordinator inbox (mid-turn reminder) and, while idle, through the notice wake in chat.rs as a
turn whose input is the plain user message (a new `TurnInput` kind). Not pinned yet: the order
of a subagent message and a task notice queued for the same request.

## BRIEF-8 (2026-12-01): the Agent tool, stage 2 (background subagents)

### Part 1: R19 (DONE)

What the screen does now: `Agent` with `run_in_background: true` (or a profile with
`background: true`) answers at once with the original's launch text (zc-core's formatter on
`AgentOutput::AsyncLaunched`, output file line included when the caller has Read or Bash); the
child runs on its own registry thread (`polybius-subagent`) under its own cancel token, detached
from the turn; the sidebar lists it as running until it ends. Its answer or failure goes to the
parent's ports (lane t2's `complete_background_agent` / `fail_background_agent`: output file,
registry entry, one notice, the wake), so the model reads the `<task-notification>` in an idle
notice turn or as a mid-turn reminder. TaskOutput reads it (`not_ready` / `timeout` while it
runs, `success` with `<output>` after); TaskStop stops it (the original's answer, one `stopped`
notice, its model request aborted); Escape, `/new`, `/resume` and exit stop it with no notice.
A background child's question goes to the approval panel of whichever parent turn runs then;
with no turn running it is denied with `No interactive approval handler configured for <tool>`.
Every child's command ports (foreground too) are sealed when its run ends.

Code:
- chat_subagent.rs: `BackgroundAgents` (session-level: agent id -> token, the threads,
  `wait_for_threads`, `running`, the stop registered once on the parent's ports, the prompter
  slot `enter_turn` / `turn_prompter` with `TurnPrompterGuard` that clears only its own
  generation); `BackgroundAgentStop` (R19 step 1, weak links to the ports and the agents);
  `TurnRoutedPrompter` (a background child's prompter); `run_child` (shared by foreground and
  background: child session, tools, prompter, request, usage, then the seal: `SubagentCancelled`
  + `child.shut_down()` after a cancel, else `SubagentTerminal` + adoption by the parent);
  `start_background`; `agent_output_file`; `BACKGROUND_NOT_BUILT` removed;
  `BACKGROUND_WITHOUT_REGISTRY` for a session without command ports (unreachable on the screen).
- chat_session.rs: fields `background_agents`, `agent_output_root` (`default_agent_output_root`:
  `<storage>/cli/agents` beside `<storage>/cli/exec`, nothing written until a background child
  ends), `exec_options` + `with_exec_options(options)` (a child's command ports are now made from
  the parent's adapter options, before they always used the screen's real options);
  `shut_down` waits up to 3 s for stopped background children's threads.
- chat_approval.rs: `ScreenPrompter::without_handler(session, origin)` and
  `no_approval_handler_reason(tool)`: the CLI broker's deny, interpreted as every broker answer.
- chat_agent.rs: a turn whose tools offer Agent and have a prompter holds the session's prompter
  slot for its run.

Probe: lanes/t3/background_agent_probe.ts (`HOME=$PWD/lanes/t3/scratch/agent-probe ./x js
--preload ./lanes/t3/sea_stub.ts lanes/t3/background_agent_probe.ts`): a CLI-like broker, a
background child asking for Bash after the parent's turn ended. Printed: the child reads
`No interactive approval handler configured for Bash` (role tool), the handler is not called
(0), no file made, the idle notice `<result>The command was not allowed.</result>` with
`<tool_uses>1</tool_uses>`.

Tests (new, agent_loop.rs `subagents::background`, scratch session: commands, HOME and agent
output files under the test executable's directory; each proves the child's thread ended with
`wait_for_threads`): `a_background_agent_answers_and_its_notice_starts_an_idle_turn` (launch
text = agent_texts.json `resultLaunched` with id and file; running task backgrounded with the
output file; sidebar `Subagents (1)`; one wake; idle request carries the completed notice;
output file; `Subagents (0)` / `Ended (1)`), `task_output_reads_a_running_background_agent_and_
then_its_answer` (not_ready; blocking read through the end; notice in the next request once),
`task_stop_stops_a_background_agent_and_aborts_its_request` (answer text, one stopped notice,
killed, output file `Background agent task stopped.\n`, one child request),
`escape_stops_a_running_background_agent_without_a_notice` (no notice, no wake, row cancelled),
`a_background_childs_question_with_no_parent_turn_running_is_denied` (slot held during the turn,
empty after; pinned denial; no approval event; no file),
`a_sealed_child_is_not_woken_by_its_own_background_command` (child's command completes after
the child ended: child queue empty, parent queue holds only the agent's notice, no wake, no
child request). Removed: `run_in_background_is_refused_with_a_plain_text`. Control: with the
terminal seal removed the sealed test fails at the child-queue assertion (run, then reverted).

Counts (`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`): polybius 154 passed (lib 80,
agent_loop 23, approval 23, bash_tool 19, file_tools 3, home_file 3, tools 3), 0 failed.
Repeats: the `background` filter 40 times, the whole agent_loop binary 10 times, all passed
(a first run of 10 had 1 failure: the test's placeholder substitution broke when a random id
began with `agent_2`; fixed with markers). Clippy (`clippy-mine -p polybius`): 0 findings.
After the run `~/.zcodium/cli/agents` and `~/.zcodium/cli/db` do not exist.

Decisions and deviations:
- Escape, `/new`, `/resume` and exit stop background children (the coordinator's D3).
- The child's output files: only `output.txt` and `task.output` (lane t2's writer);
  `metadata.json` is not written; a foreground child's registry entry has no output file.
- A launch whose Agent call was already cancelled answers `Cancelled` and registers nothing
  (the original's start throws and removes the entry).
- A notice turn's prompter also serves background children (the screen opens notice turns with
  its own panel; in the CLI a runtime-started turn has no `activeRequestPermission`).

Not verified: a live model run; a background child's question while a later parent turn runs
(routed to that turn's panel; untested); exit with a child blocked in a long foreground Bash
call (the 3 s wait).

### Part 2a: R15b (DONE)

- chat_agent.rs: the agent listing reminder is saved with `recorder.agent_listing(facts, delta,
  body)` (the delta `step_reminders` has just recorded as the session's last), in the reminder
  loop, so after the prompt (or idle notice) row and before the first `step_started`; a call
  never started because the turn was cancelled is settled with `failed_execution(..,
  ToolCancelled, "Tool execution cancelled")`.
- chat.rs: `reopen_session` records `loaded.agent_listing` (the saved deltas) instead of
  rebuilding the listing; the restored listing parts stand in front of their round's prompt
  through the existing step-1 lead messages. `restore_agent_listing` removed (the stage-7
  deviation "rebuilt on reopen" is gone). A session saved by an earlier build has no listing row:
  the next request sends the full listing, as the original would.
- Tests: `sessions::a_call_cancelled_before_it_started_is_saved_as_cancelled` (two calls in one
  step, Escape while the first waits on the panel: the second's row is error `Tool execution
  cancelled` without model text, its file not written, no process started); updated
  `a_turn_with_tool_calls_is_saved_in_the_originals_order` (4 messages: prompt, listing, two
  assistant; first part the listing) and `escape_leaves_what_streamed_..` (listing first);
  `a_reopened_session_paints_..` also checks one listing in the next request and the saved
  deltas equal the live ones.

### Part 2b: prompt rate (DONE)

Cause of `prompt ~5650.6 tok/s`: the `~` marks this side's estimate (new tokens over the wait
until the first event). After a reopen the screen knows no previous request (`prior_prompt` 0),
so the whole history counted as new; a server that answered from its cache reports
`prompt_n` 0 or 1, which the server branch ignores (< 2), so the estimate was shown as a rate.
Rule now (`PromptWork::shows_rate`): a rate only for 512 or more tokens the server itself
reported processing (progress report or timings); an estimate always shows count and time
(`~6000 new in 1.1 s`). The estimate is kept as the source when the server reports fewer than
two tokens (the predecessor's test of a server that reports a fresh 5,300-token prompt as cached
after 9.5 s: the count and the wait are the only real figures there). Tests: the painted rows of
`prompt_speed_rows_show_count_and_time_under_512_new_tokens` gained the live case (6,000 tokens
until 1.062 s, without timings and with timings of 1 processed token: sidebar `prompt speed
~6000 new in 1.1 s`, status `prompt ~6000 new in 1.1 s  gen ..`); four pins changed with the
rule (estimate rates `~12000.0 tok/s` and `~666.7 tok/s` now `~1200 new in 0.1 s` and `1.5 s`;
at 80 columns the longer badge leaves no room for the `/ commands` hint in three panel tests).

### Part 2c: `/resume` time (DONE, no code change)

Probe lanes/t3/resume_time_probe.ts (`TZ=Europe/Berlin ./x js lanes/t3/resume_time_probe.ts`, run
again under this fixture zone by lane t18 run 20):
the original's `buildSessionSelection` prints `meta` `2026-12-01 11:34 | root` for an update at
2026-12-01 11:34:56 UTC while the local time is 12:34 (offset -60 min), for a Date, a number
and an ISO string alike; `formatTime` is `toISOString()` (UTC) cut to the minute, and the TUI's
selection panel prints `meta` as it is in parentheses. Lane t2's `chat_store::format_time` does
the same, so a live reading of 11:34 at another local time is the original's behaviour. Test: the
session commands test pins `2026-12-01 11:34 | root` for that instant (run also under a zone
other than UTC).

### Counts after part 2

`ZC_LANE=t3 ./x test -p polybius --no-fail-fast`: 155 passed (lib 80, agent_loop 24, approval
23, bash_tool 19, file_tools 3, home_file 3, tools 3), 0 failed; `-p zc-core`: 176 passed, 0
failed (no zc-core file changed). agent_loop binary repeated 15 times: 15/15 ok. Clippy
(`clippy-mine -p polybius`): 0 findings; `fmt-mine` clean; no non-ASCII character in the touched
files. `~/.zcodium/cli/agents` and `~/.zcodium/cli/db` do not exist after the runs.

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
