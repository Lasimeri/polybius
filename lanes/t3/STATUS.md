# Lane t3 status

Stage reached: second block reported. Done since the first report: lane t2's R1 and R2,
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
