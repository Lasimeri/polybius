# Lane t3 status

Stage reached: first block done (repairs 1 to 3, stage 1 approval panel, stage 2 Write and Edit).
Stopped as the brief says; stages 3 to 5 and repairs 4 to 6 not started.

## What the screen does now

- Tools offered: Read, Write, Edit (plus whatever lane t2's `chat_tools_exec::entries()` adds).
- Default permission mode as ZCodium's build mode (`chat_tools::DefaultModeGate`): Read runs;
  Write and Edit ask (`Tool has side effects and requires approval`, rule `mode.build.sideEffect`);
  a high-risk tool (Bash) asks with `High risk tools require explicit approval`.
- A call that asks parks the turn's worker; the approval panel replaces the input box
  (title `Approval required: <tool>` in the warning border, one cell of padding, rows: reason or
  the input's `description`, the input preview (command, or JSON cut to 120 cells), Bash scopes,
  `Allow once` / `Always allow in this project` / `Deny` with `>` on the selection, help row
  `Up/Down choose, Enter confirms, Esc denies`). Rows are word-wrapped to the panel width with the
  original's heights. Selection starts on Deny. While it is open every key belongs to the panel
  (as in the original); the status row shows `Approval required for <tool>.`; after the decision
  the status row flashes `Permission approved for <tool>.` / `Permission denied for <tool>.` /
  `Permission approved for this project for <tool>.`.
- Model texts: approval runs the tool; Deny and Escape give `Denied in TUI` (error result);
  a turn stopped while the panel is open gives `Permission request cancelled`.
- `Always allow in this project` adds the request's suggested rule (tool + subject: path or
  command) to the project ruleset; later calls matching it run without a prompt (Write also
  matches an Edit rule, `prefix:*` and `*` rules as the original).
- Write and Edit end to end: the original's texts for every success and failure, read-before-write
  and stale checks, CRLF kept, parents created, the diff in the tool row (12 rows with line
  numbers, diff tones, `... diff truncated`).
- Tool rows: every tool is titled as app-tool-transcript.ts does (pinned for all 17 tools and the
  generic summary: 28 rows). The original titles only Read and Edit (`Read <path>`,
  `Edit <path>`); every other tool shows `Tool <name> <status>` in the status colour and its
  summary rows (`command: ...`, `file_path: ...`). The brief's "Bash shows its command or
  description" is not what the original does: Bash's row is `Tool Bash running` with
  `command: <command>` under it, and the description is not shown.
- Progress rows: `outputPreview.text` of the `tool_call_progress` payload, else the tails.

## Checks (last run, see the report for counts)

- `ZC_LANE=t3 ./x mine -p polybius -p zc-core -p zc-tui -p zc-adapters`: no diagnostics in lane
  t3's files; whole build 0 errors, 0 warnings.
- `ZC_LANE=t3 ./x clippy-mine -p polybius -p zc-tui -p zc-core`: no findings in lane t3's files.
- `ZC_LANE=t3 ./x test -p polybius -p zc-core -p zc-tui`: polybius 41 unit + agent_loop 3 +
  approval 4 + file_tools 3 + home_file 3 + tools 2; zc-core 90; zc-tui 17; 163 passed, 0 failed.
- With `ZC_REF_REQUIRED=1`: the golden tests of chat_tools (2), agent_loop (3) and
  context::builder (2) pass (the reference tree is present here).
- `grep -nP '[^\x00-\x7F]'` over every changed file and the probes: nothing.
- lanes/t3/scratch/fileprobe-<pid>/ are the probe's own scratch files (96 KB), not for the repo.

## Probes (run with `./x js <file>`)

- `lanes/t3/tool_transcript_probe.ts`: titles and summary rows of every tool.
- `lanes/t3/approval_probe.ts`: build-mode decisions, suggested rules, project-rule matching,
  panel rows and heights at three widths, keys, results, requester statuses, workflow bypass,
  cancellation, the model's text after a denial.
- `lanes/t3/file_tools_probe.ts`: 40 Write/Edit/Read calls on real files: outputs, model texts,
  displays, file contents.

## Files

| file | state |
|---|---|
| zc-tui app_approval.rs | done (question-state branch arrives with AskUserQuestion) |
| zc-tui app_approval_panel.rs | done (QuestionPanel branch arrives with AskUserQuestion) |
| zc-tui app_permission.rs | done except the AskUserQuestion branch (question state, invalid input); blocking requester with callbacks instead of React state |
| zc-tui app_model.rs | partial: + `ApprovalPrompt` (without cleanup/reject: the waiting thread owns cancellation), `ApprovalDecision::as_str` |
| zc-tui app_tool_diff_display.rs | done |
| zc-tui app_tool_transcript.rs | unchanged code; pinned against the original for every tool |
| zc-core tool/diff.rs | done |
| zc-core tool/handlers/write.rs | done except memory-origin stamping (no memory root on the screen), telemetry, read-state metadata recorder |
| zc-core tool/handlers/edit.rs | done, same exceptions as Write |
| zc-core tool/handlers/read.rs | `find_similar_filename` and `create_read_trace` now `pub(crate)` for Edit and Write |
| zc-core tool/executor/result_display.rs | partial: the file-diff branch; Bash, CUA, node REPL, workflow, MCP, SendMessage, TaskStop, TaskOutput, RespondToCoordinator displays not ported (the TUI draws only file diffs) |
| zc-core tool/executor/permission_suggestions.rs | done |
| zc-core tool/executor/permission_rules.rs | done |
| zc-core context/builder.rs | tests skip without the reference tree, fail with ZC_REF_REQUIRED |
| polybius chat_approval.rs | done: ScreenPrompter, broker request, panel, key names |
| polybius chat_tools.rs | DefaultModeGate (interim, build mode), Ask carries the decision, handler failures, file diff display, Write and Edit registered |
| polybius chat.rs, chat_view.rs, chat_client.rs, chat_state.rs, chat_session.rs, chat_agent.rs | approval queue and keys, panel with heights and padding, status row, NetEvent::Approval, project ruleset, progress preview text |
| polybius tests/approval.rs, tests/file_tools.rs | new |

## Decisions and deviations

- The panel's choices are the original's three (`Allow once`, `Always allow in this project`,
  `Deny`). The brief named "allow always for the session" and "deny with a text for the model":
  neither exists in the TypeScript TUI panel, so neither is offered.
- Escape on the panel denies (`Denied in TUI`) and the turn goes on, as in the original; it does
  not stop the turn. All keys go to the panel while it is open (Ctrl+C included), as in the
  original; the mouse wheel still scrolls.
- The project rules live in the chat session (ZCodium persists them in its session store); they
  last until the chat screen exits.
- The status row stays under the panel (lane t1's layout); it shows the requester's status.
- DefaultModeGate is an interim copy of the build-mode path of permission/service.ts
  (userInteraction, alwaysAsk, project allow rules, checkBuildMode); stage 3 replaces it with the
  service.
- The diff is drawn as the 12 display rows; the original's Shiki side-by-side view is not carried
  (no highlighter; lane t1's documented deviation).

## Cross-lane (lane t2, coordinator)

- The seam of `chat_tools` changed: `ToolPermissionAnswer::Ask` carries a `PermissionAsk` (reason,
  rule id, risk, scope, approval mode), and `ApprovalPrompter::ask(&self, request, ask, cancel)`
  takes the gate's `ask` as its second argument. An allowing test prompter for Bash:
  `fn ask(&self, _: &ToolPermissionRequest<'_>, _: &PermissionAsk, _: &CancelToken) ->
  ToolPermissionAnswer { ToolPermissionAnswer::Allow }` (tests/file_tools.rs `AllowAll`).
- `ReadOnlyGate` is gone; `ChatTools::new` installs `DefaultModeGate` over the session's
  `project_permission`. The screen installs `chat_approval::ScreenPrompter` per turn.
- lanes/t1/API.md sections 4 and 5 still describe the old seam (request in REQUESTS.md).

## Not verified

- No live model run (not allowed for this lane): the panel was checked in painted grids only.
- Real-terminal key decoding of Up/Down/Enter/Escape on the panel (zc-term decodes them for the
  existing screen; the panel uses the same KeyCode values).
