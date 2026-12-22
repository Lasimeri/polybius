# Lane t23: `polybius -p` (the original's headless prompt mode)

Handover for the next run: this file. Runs 1 to 5: 2026-12-22. Start at "Where the next run
resumes".

## Run 7, item 1: the plugin chain (zc-adapters/src/plugins)

- COMPLETE ports, ten of the sixteen files: types, version_compare, source_errors, helpers,
  mcp_official_auth, markdown_frontmatter, hook_sources, ui_surfaces, mcp, plugin_components.
  Still one-line skeletons: atomic_directory, official_marketplace, zip_source,
  github_archive_source, marketplace, index.
- `plugin_leaves_probe.ts` / `.out`: 356 rows of the pure functions (version comparison, source
  redaction and error texts, official auth, paths, frontmatter, GitHub addresses, zip source
  values). 308 are read by tests and equal; the other 48 wait for github_archive_source.rs
  and zip_source.rs and are not compared yet.
- `plugin_parts_probe.ts` / `.out`: 36 plugin trees, each with 8 results (value and diagnostics):
  hook sources, hook events, panels, server definitions, resolved servers under two sets of
  options and environment, components loaded, unloaded and without a manifest. All equal; the
  tests build the same trees beside the test executable.
- ONE ERROR TYPE for the directory: `PluginError` (source_errors.rs); its kinds are the classes
  the TypeScript files declare.
- Deviations: `${user_config.toString}` and other names every JavaScript object inherits are
  missing values here (mcp.rs header). Directory entries are sorted by name (node's order; the
  probe sorts its lists because bun does not).
- READ, NOT PROBED: node's sorted directory order; the texts of system errors other than EISDIR
  on a read.
- Counts: zc-adapters 264 before, 276 after.

## Run 6, item 0: the order of two calls during the stream (R-T18-18)

- streaming_tool_coordinator.rs: one latch per accepted call; the next call waits for it ahead of
  its pending part; it is set once the call's scheduled events are out and on every other way out.
  Nothing else of the event order changed (R-T23-13 stays open).
- THE PLACE OF THE WAIT, decided by order_probe_original.out: in every row with two or three calls
  that run during the stream (oa-two, oa-two-slow, an-two, an-two-slow in both of its orders,
  oa-three, an-three, oa-split, an-split) `scheduled#1` stands before `tool_call#2` and
  `tool_call_closed#2`, and `scheduled#2` before `tool_call#3`. The pending part is written after
  the call is accepted, so the wait stands ahead of it, not directly ahead of the scheduled events.
- Seven tests in the file. Without the latch (run once): 200 of 200 runs out of order for two calls
  (`closed#T2 scheduled#T2 closed#T1 scheduled#T1`) and for three; with it 0 of 200. A failed, a
  panicking and a stopped first call do not hold the second; a dropped runtime leaves no waiter.
  OPEN, read and not tested (no seam for it, and none is to be added): the runtime gone between `accept` and the thread's first line (the latch is
  dropped there like on the other ways out; the drop has its own test).
- FOUND, not this lane's: `agents_screens` in crates/polybius/tests/runtime_screen.rs (line 4698)
  reads the transcript right after submitting `/agents` and does not wait for the list. That is the
  sometimes failing `a_background_subagent_and_its_notice_on_both_paths` (1 of 5 runs here). The
  latch cannot act there: the scenario has one call per answer.

## Run 6, item 1: `polybius hooks ...`

- main.rs hands a command line that starts with `hooks` to zc-cli, like `-p`. The other subcommands
  and the usage line are unchanged.
- `hooks_program_probe.ts` / `.out`: 48 runs of the original as a program (see its header). Test
  `hooks_command` in headless.rs: 48 of 48 equal in output, error output and exit status, the
  digests included, under path paddings 0, 3 and 12.

## Run 6, item 2: the command center

- Complete ports in crates/zc-cli/src/command_center: types, effort_options, formatters, history,
  metadata, model_selection, modes, selections, create, command_center, handlers/{custom, dwf,
  effort, expert, goal, locale, mcp, mode, model, plugins, skill}.
- `command_center_probe.ts` / `.out`: the original's `createCommandCenter` with a fixed
  application: 186 commands (answer or error, and every call into the application with its
  arguments) and 7 rows of the history filter. All equal (tests in create.rs).
- Banned and left out: login_flow.rs, the bodies of `/login` and `/logout`, `isLoginRequired`
  (create.rs and types.rs headers). `/logout` answers with the original's text for a client without
  a logout; `/login` answers "Login is not available in this client." (this port's own text). Not
  in the record.
- Read, not probed: the sort order of `/mcp` and `/plugins` for names beyond those of the record
  (zc-core's `locale_compare`, itself pinned by a probe).
- WIRED: `/goal` (next section). NOT WIRED: `/expert`, `/skill` without a name, unknown names.

## Run 6, item 2: `/goal` in `polybius -p`

- `headless_probe.ts goal` writes `headless_goal_probe.out`: 13 runs of the original (no goal, set,
  show, a second goal refused with exit 1, pause, resume, replace, clear, and the JSON forms).
  Test `goal_command` in headless.rs: 13 of 13 equal under path paddings 0, 3 and 12. The seconds
  of a goal are masked (they depend on the machine).
- FACT (probed): with `/goal`, `--output-format stream-json` prints the one JSON summary and no
  events.
- State of the files of this block:
  - bootstrap session_facade.rs: ported from all 909 lines but two members, named in its header:
    `listMcpServers` (R-T23-19 below) and the resource `browser_session` of the close (the
    runtime's method is compiled out until the node REPL is ported). PROVEN by the recorded runs:
    readTarget, setTarget, updateTargetStatus, clearTarget, getMode, close with the session store.
    READ, NOT PROBED: everything else (setMode, setModel, setThoughtLevel, setLocale, the MCP
    members, the App tools, checkpoints, fork, the text calls, the recovery of an interrupted goal
    run, the deadlines of the close). It has no unit test of its own.
  - bootstrap locale_selection.rs: complete (10 lines), read, not probed; reached by setLocale only.
  - cli prompt_command.rs: `runPromptCommandCenterCommand` is there; its application object has
    the members `/goal` reaches (goal, mode, model, locale, theme, level, submit).
  - cli bootstrap_loader.rs: still the stand-in; it now builds the session facade, and `close()`
    goes through it. Deviation: `prepareResume` is the whole user execution boundary there (it also
    settles the shell); only listCheckpoints and forkFromCheckpoint would notice.
- R-T23-19, REQUEST: crates/zc-bootstrap/src/mcp_config.rs (not in this lane's list) lacks
  `listMcpServerStatuses`, `getConfiguredServerStatus`, `getConfiguredServerError` (mcp-config.ts
  lines 64 to 93 and 199 to 218). Give the file to this lane or have them added.
- Refused by a hook in this run: one command, because a path below target/t23 has a component named
  like the forbidden temporary directory. Not repeated.

## Run 4 (commit 6e1a917), written down by run 5 from the coordinator's list

- The ledger payload of a streaming tool has its four safety fields in front (R-T23-15 DONE).
- An observation event of a model request carries all fields of its terminal event in the recorded
  order; the places of `providerRequestId` and `usage` in a failure are probed and right.
- Records: `wire_orders_probe.out` (20 rows); for the event order `order_probe_original.out` (30
  stream shapes, 20 runs each: 29 shapes give one single order, one gives its order in 19 of 20)
  and `order_probe_ticks.out`.
- R-T23-17 OPEN (a request): a permission rule value has two key orders in the original. Bash's
  own suggestions write `ruleContent, toolName`, the default suggestions `toolName, ruleContent`.
- R-T23-13 (the order of events around a tool call) is prepared separately, not in this tree. Not
  this lane's until the coordinator says so: streaming_tool_coordinator.rs, events.rs, model.rs,
  turn_model_step.rs (zc-core runtime/methods), runtime/internal.rs, all of zc-net and zc-aisdk.

## The owner's order (2026-12-22, 03:13), which changes the scope rules of this lane

The owner's words, verbatim: "Port everything, don't reuse code."

How the coordinator applies it to this lane (the coordinator's reading, received by run 2 as a
message at about 03:15; the owner's words are only the line above):
1. Every file is ported from its TypeScript original, one file to one module, IN FULL. No file on
   the path is replaced by a call into the screen's host code (`crates/polybius/src/chat*.rs`) or
   by a shortened stand-in. Code that already is a port of the original (create_app.rs,
   runtime_config.rs, model_factory.rs, the adapters, zc-core, the session store) is called the
   way the original calls it: that is the port, not reuse.
2. "Not on the headless path" is an ORDER OF WORK, not a cut: such files are marked "later" and
   are ported after the headless path works. Where the headless path meets one of them, that file
   is ported instead of a placeholder. Where a thing cannot run in this build, the file is still
   ported and returns what the original returns when that thing is unavailable.
3. The only files that stay unported are under the owner's own earlier ban: the Z.ai / Zhipu /
   BigModel account service (login and logout commands, auth_login*, account token caches,
   coding-plan keys, the standalone account provider runtime) and anything that would open a
   connection to a Chinese API. They are marked "banned by the owner".
4. Run 1's ten files: a shortened stand-in is completed from the original (file states below).
5. This order is recorded here.

## Requests to the coordinator

- R-T23-1: polybius depends on zc-cli. DONE, commit bc0890c. From now on a compile error in zc-cli
  also stops lane t18's builds: keep the tree compiling between steps.
- R-T23-2, RULED: the rest of create-app.ts (original lines 1 to 559, 571 to 739, 794 to 1300)
  goes into crates/zc-bootstrap/src/app/create_app.rs and nowhere else. The file is lane t18's
  while that lane runs. Order: (1) port every file createZCodeApp needs that is this lane's
  (survey row 34 and whatever else those lines import that is still a skeleton), in full, with
  tests; (2) when create_app.rs is the next thing needed, send the coordinator one line and the
  file moves into this lane's list. Do not change the signatures of `CreateAgentRuntimeInput`,
  `assemble_agent_runtime_deps`, `create_agent_runtime` (chat_runtime.rs calls them); a needed
  change is a request. (3) zc-cli bootstrap_loader.rs ends as the port of the 8-line original.
- R-T23-3, RULED as R-ROOT-5 (the coordinator's ruling; the owner may overrule it):
  1. The four data_root files are ported in full with the actions fresh, migrate and fail; the
     action variable is read through `zc_shared::port_env`.
  2. A root that exists WITHOUT a marker is adopted: the marker is written in place, nothing is
     moved, whatever the action variable says. A marker that names a foreign product or cannot be
     read is handled as the original does.
  3. The list of legacy root names looked for in a home directory is EMPTY (the owner's order of
     2026-12-21: nothing of the original's home directories is read, copied or moved); tests drive
     the migration code with explicit scratch directories.
  4. Proof before any call from polybius, in a scratch home: (a) a root with files and no marker:
     every file byte-identical afterwards, the marker exists, no sibling directory; (b) no root:
     created with its marker; (c) a foreign marker with the action fail: non-zero exit, nothing
     written or moved; (d) decoy directories with the original's names are byte-identical.
  5. Only then does `polybius -p` call the initializer. The call for the existing subcommands
     (chat and the others) is a request for after lane t18's run.

- R-T23-18, GRANTED (run 5): crates/zc-adapters/src/plugins/*.rs except mod.rs are this lane's
  (16 TypeScript files, 6,639 lines). Conditions: no address of the vendor is built in
  (marketplace.ts line 53, `https://cdn-zcode.z.ai/zcode/official-plugin/assets/`: the base
  address becomes a parameter without a default, an icon without a local file resolves to
  nothing; every further vendor host in the sixteen files and in bootstrap/src/plugins.ts is
  treated the same and listed here). github.com and api.github.com stay as in the original. No
  test and no probe contacts a real host.
- bootstrap/src/provider-endpoint-routing.ts, RULED: banned by the owner. It loads the vendor's
  account token and routes to the vendor's endpoint origin (lines 41 to 62). The headless path
  gets the absent value the original uses when no account is signed in (to be probed).

## Deviations

- Data root: rules 2 and 3 of R-T23-3 above (in the headers of initializer.rs and migration.rs).
- paths.rs: getProviderWorkspaceConfigDir names this program's data root, not the official
  client's directory.
- session_mapper.rs: an ISO text in `startedAt` of a started tool call becomes milliseconds (the
  original has a Date there).
- process_name.rs: this program's names; the title is written to /proc/self/comm.
- shutdown.rs: signals arrive on a thread; no V8 coverage flush.
- run.rs: the version is this program's (0.1.0; the recorded original says 0.0.0).
- env.rs: the beta channel's storage directory is named after this program's data root; the debug
  and tip output of the dotenv package is not ported.
- builtin_prompt_command.rs: the prompt of `/init` names this program's project directory and data
  root (the help entry of `/init` in zc-shared still says `~/.zcode/AGENTS.md`, as the original).
- workspace_hook_trust_cli.rs: the text of a JSON syntax error in the user's file is serde's (not
  probed).
- locale.rs: the runtime's own locale is the constant en-US.
- process_provider_registry_runtime.rs, provider_runtime_env.rs, session_store.rs, sessions.rs,
  runtime_event_subscriber.rs, headless_workflow.rs: see each file header (run 1).

## Stand-ins still in the tree

- crates/zc-cli/src/bootstrap_loader.rs: `create_zcode_app` in place of createZCodeApp. Goes when
  create_app.rs is complete (bootstrap/src/app/create-app.ts).
- crates/zc-cli/src/prompt_command.rs, "is not available in this build yet" (`NOT_PORTED`):
  `/skill` without a name (cli/src/skills-command.ts), `/expert` and names that are no built-in
  command (the command center is ported since run 6; missing behind it:
  bootstrap/src/custom-commands.ts, custom-command-prompt.ts, app/workflow-methods.ts,
  app/workflow-facade.ts). `/goal`: done in run 6. `/login` and `/logout` stay out: banned. Not called: the custom
  commands in the list of `/help`. (`/init`, `/workflow` and the hook trust diagnostic: run 5,
  done. The endpoint routing port: banned.)
- crates/zc-cli/src/run.rs line 337, the same text for the commands tui, app-server, agent-server,
  commands, plugin, plugins, skills (their files: cli/src/tui-*.ts, commands-command.ts,
  plugin*.ts, skills-command.ts; the app-server: bootstrap/src/zcode-protocol*). login and logout
  stay out: banned.
- crates/zc-cli/src/headless_browser.rs: `--browser-use=headless` answers that it is not available;
  the managed browser runtime (`createManagedCdpBrowserRuntime`) is missing.

## Where the next run resumes

What the command center (types.rs) expects from the files that are missing:
- custom_commands.rs: `listZCodeCustomCommands` as `CommandCenterDeps::list_custom_commands`
  (a `CommandCenterCustomCommandListOutcome`), `loadZCodeCustomCommand(name)` as
  `load_custom_command` (an error whose text contains "not found" means there is no such command,
  every other error is shown), `isReservedZCodeSlashCommandName` for the routing in
  prompt_command.rs (original lines 471 to 507: asked BEFORE the load). A name that resolves goes
  to `submitPrompt` as it is written; one that does not goes to the command center, which says
  "Unknown command". Remove `None` from the refused names in `run_prompt` then.
- workflow_facade.rs and workflow_methods.rs: `expert_workflow_status`, `run_expert_workflow`,
  `resume_expert_workflow`, `stop_expert_workflow` of `CommandCenterApp` (run id in, response and
  trace id out). Remove `Expert` from the refused names in `run_prompt` and add it beside `Goal` in
  `submit`.
- skills.rs: `list_skills` for `/skill` without a name (in `-p` the original answers that itself,
  prompt-command.ts, not through the command center).

1. The plugin chain, leaves first: zc-adapters plugins/* (R-T23-18; ten of sixteen files done in
   run 7, next: atomic_directory, official_marketplace, zip_source, github_archive_source, then
   marketplace, index) -> bootstrap
   lib_/plugin_storage_lock, app/official_plugin_*, app/bundled_plugins (its asset set is an
   input, empty in this build), plugins.rs -> custom_commands.rs, custom_command_prompt.rs,
   skills.rs -> cli skills_command.rs, commands_command.rs, plugins_*.rs and the custom command
   branch and the `/help` list of prompt_command.rs.
2. workflow_facade.rs and workflow_methods.rs (`/expert`), recorded like `/goal`:
   `headless_probe.ts goal` is the model.
3. The partial files (the table "File states" and the survey); the members of session_facade.rs
   that are read and not probed; R-T23-19.
4. Survey row 34, then the missing ranges of create_app.rs (original lines 1 to 559, 571 to 739,
   794 to 1300; lines 452 to 466 and 537, the shell, are in bootstrap_loader.rs today).
5. OPEN from item 0: no test for the runtime gone between `accept` and the thread's first line in
   streaming_tool_coordinator.rs (read only; no new seam for it).

## Probes of the original

- `headless_probe.ts` / `headless_probe.out` (run 1; recorded again by run 5): the original CLI
  from source (`ref/ZCodium-build/apps/zcode-cli/packages/cli/src/main.ts`, under bun with
  `lanes/t3/sea_stub.ts`; the bundle `dist/zcode.cjs` stops under bun with "Failed to fetch
  builtin module") as a child process per case, against a scripted chat-completions server on
  127.0.0.1 (port 0). One home and project per case, reused, in
  `target/t23/probe-scratch/headless/orig-<case>`. The user file
  `<home>/<data root>/cli/config.json` declares provider `local` (openai-compatible, `baseURL` the
  server, `apiKey: "k-test"`, model `m`) and `model: "local/m"`. 17 cases: the 16 of run 1 and
  `server-error-fast` (the server answers `retry-after: 0`: the same 11 requests without the
  delays).
  What run 5 changed: the old answer of write-yolo held 30 characters of a machine path (the
  server now writes PROJECT for the project directory before it cuts at 60); the record holds the
  placeholders SCRATCH, ORIGINAL and REPO and no machine path.
  TRAP of a reused home: the first start imports the user file into
  `<data root>/v2/provider_config.json` with the server's address; a later run has another port
  and fails with "Cannot connect to API". The probes rewrite the port there at setup.
- `parse_args_probe.ts` / `parse_args_probe.out` (run 2 extended and recorded it): 69 command
  lines, 12 protocol invocations, 8 `--workflow-mode` values. Equal: 69, 12, 8.

TRAP: the original's data root initialization moves a data root without its marker file
`<root>/<root>-root.json` aside (`<root>.unowned-<time>`) and starts a fresh one, so a user file
written before the first run is lost. A probe writes the marker first.

Run 5's records: hook_trust_probe.out (11 cases, 33 calls; needs HOME in its scratch directory, see
its header), hooks_command_probe.out (31 command lines), prompt_hooks_probe.out (11 cases of
`runPrompt` with a fixed application), builtin_commands_probe.out (27 rows); seven more cases in
headless_probe.out (`init-command`, `workflow-command`, `workflow-disabled`, `help-command`,
`hooks-*`). FACT (probed): the original's `-p` prints no hook trust diagnostic for the hooks of an
untrusted project, with hooks on or off in the user's file, for a prompt hook and for a tool hook:
its configuration keeps them out before the runner. The texts of the diagnostic come from
prompt_hooks_probe.out.

Run 3's records (scripts beside them): status_events_probe.out (76 events, 48 failures),
turn_payload_probe.out (34 rows), context_source_probe.out (36 cases), stream_compare.out (seven
scenarios), http_errors.out (18), read_order_*.out. Tests read the first three and http_errors.out.

Recorded facts (probed):
- text: stdout = the answer + `\n`, stderr empty, exit 0. One main request.
- json and `--json`: pretty JSON (2 spaces, `formatJson`), keys in this order: sessionId, traceId,
  turnId, response, usage {source, modelRequestCount, inputTokens, outputTokens, totalTokens,
  cacheReadTokens, cacheWriteTokens, reasoningTokens, webFetchRequests, webSearchRequests},
  eventCount (11 for a plain answer), projection {status "idle", turnCount 1, totalTokenCount,
  contextUsed, contextWindow (200000)}; exit 0.
- stream-json: one JSON line per mapped protocol event (`session.titleUpdated`, `turn.started`,
  ... with eventId, payload, seq, sessionId, timestamp, traceId, turnId, type), then the result
  line `{"type":"result",...}`.
- read tool: the Read tool runs (default mode of `-p` is yolo); answer printed; exit 0.
- Write with `--mode build`: the tool is refused with the tool result
  "No permission client configured for Write"; the turn still ends normally, exit 0.
- Write without `--mode` (yolo): the file is written.
- server error (HTTP 500 every time): 11 requests (1 + 10 retries), stderr ends with
  `Error: Turn execution failed (traceId: <id>)\n` (before it, bun's dump of the AI SDK error
  object: runtime noise of bun, not a contract), exit 1.
- `-p "  "`: stderr `--prompt requires non-empty text.\n`, exit 1.
- stdin: the original does NOT read a prompt from standard input. `-p -` sends the text `-` as
  the prompt; `-p` without a value: stderr `Option '-p, --prompt <value>' argument missing\n\n`
  followed by the help text, exit 1.
- `--output-format xml`: stderr `--output-format must be one of text, json, stream-json
  (received: xml).\n`, exit 1.
- resume: `--resume <id>` of the first run's session continues it (the second request carries
  the first prompt); `-c` continues the latest session of the directory; `--resume ses_unknown`:
  stderr `Error: Session not found: ses_unknown (traceId: <id>)\n`, exit 1.

## Survey: the headless path, leaves first

Path: `cli/src/main.ts` -> `run.ts` -> `prompt-command.ts` -> bootstrap module
(`createZCodeApp`, `startProcessProviderRegistryRuntime`, `resolveLatestSession`,
`mapSessionEvent`, ...). States: skeleton, partial, done, later (ported after the headless path
works), banned by the owner.

Order: `text` and `json` end to end first; then zcode_protocol/session_mapper.rs and the files it
imports for `stream-json`; then the files marked later.

### zc-cli (crates/zc-cli/src)
| # | file | TS lines | state |
|---|---|---|---|
| 1 | arguments.rs | 231 | done |
| 2 | workflow_mode.rs | 51 | done |
| 3 | cwd.rs | 34 | done, not probed |
| 4 | runtime_event_subscriber.rs | 45 | done, no test |
| 5 | env.rs | 141 | done, 28 recorded rows equal |
| 6 | locale.rs | 25 | done, 10 rows equal |
| 7 | help.rs | 9 | done, 6 rows equal |
| 8 | process_name.rs | 12 | done |
| 9 | shutdown.rs | 141 | done, not probed (3 tests with values read from the source) |
| 10 | provider_runtime_env.rs | 146 | partial |
| 11 | headless_browser.rs | 20 | stand-in for the managed browser runtime |
| 12 | sea_playwright_runtime.rs | 137 | later |
| 13 | cli_types.rs | 141 | partial: grows with the commands |
| 14 | bootstrap_loader.rs | 8 | stand-in, to be replaced (R-T23-2) |
| 15 | resume.rs | 30 | done; end to end equal |
| 16 | headless_workflow.rs | 381 | done except the injectable sleep; expected values not probed |
| 17 | command_center/* (create, slash_commands, types, slash_command_types, selections, effort_options, formatters, history, metadata, model_selection, modes, utils, slash_command_help, handlers/*) | about 1,500 | done: slash_commands, slash_command_types, slash_command_help, utils (118 rows equal); the rest skeleton, met by `/goal`, `/expert`, unknown commands |
| 18 | command_center/login_flow.rs | 159 | banned by the owner |
| 19 | command_center_custom.rs, custom_command_expand.rs | 105 + 105 | done, 9 rows equal |
| 20 | skills_command.rs | 248 | skeleton; met by `-p "/skill"` without a name |
| 21 | login_command.rs | 154 | banned by the owner |
| 22 | prompt_command.rs | 662 | partial: prompts, `/init`, `/workflow`, hook trust diagnostic (11 rows equal) done; `/skill` list, `/goal`, `/expert`, custom commands open |
| 23 | run.rs | 660 | partial: every option check, prompt, target, help, version, doctor, hooks; the other commands say they are not available yet |
| 23a | hooks_trust_command.rs | 199 | done, 31 rows equal. `polybius` itself sends only `-p` to zc-cli, so `polybius hooks` does not reach it yet (main.rs) |
| 24 | main_.rs | 144 | partial: data root, environment, provider environment, run |
| - | tui_*.rs (except tui_auth, tui_login_state: see the ban), plugin*, dwf_child_command, commands_command, protocol_*, internal_search, clipboard_*, process_errors, runtime_warnings, sea_runtime_tools | | later |

### zc-bootstrap (crates/zc-bootstrap/src)
| # | file | TS lines | state |
|---|---|---|---|
| 25 | app/process_provider_registry_runtime.rs | 217 | partial, no test |
| 26 | app/standalone_account_provider_runtime.rs | 327 | banned by the owner |
| 27 | provider_endpoint_routing.rs | 105 | banned by the owner (lines 41 to 62: the vendor's token and endpoint) |
| 28 | app/session_store.rs | 153 | done except the app-server's opening and the startup timer |
| 29 | sessions.rs | 52 | done, no test |
| 30 | startup_logging.rs, app/startup_marks.rs | 81 + 176 | skeleton |
| 31 | slash_command_surface.rs, custom_commands.rs, custom_command_prompt.rs, builtin_prompt_command.rs | 31 + 104 + 46 + 126 | slash_command_surface done (33 rows equal), builtin_prompt_command done (17 rows equal); the custom ones skeleton (they need plugins.rs) |
| 31a | builtin_workflow_command.rs, skill_command_overrides.rs | 66 + 12 | done, 7 and 3 rows equal |
| 32 | workspace_hook_trust_cli.rs, app/workspace_hook_trust.rs | 290 + 232 | the first done (33 calls equal); the second skeleton |
| 33 | zcode_protocol/session_mapper.rs and the files it imports | 1,541 | event half done (208 rows equal, one differs by the stated date rule), permission_options.rs (both files) done (16 rows equal); the snapshot half and message_mapper, model_mapper, slash_commands skeleton |
| 34 | the files create-app.ts calls: app/app_config_options 87, app/session_facade 909, subagents 313, app/bundled_skills 225, app/plugin_facade 112, app/plugin_runtime_features 34, log_retention 27, skill_command_overrides 12, app/model_catalog_port 87 | | skeleton |
| - | workflow, dynamic workflow, script workflow, node repl browser broker, the rest of zcode_protocol* | | later |

### zc-services (crates/zc-services/src)
| # | file | TS lines | state |
|---|---|---|---|
| 35 | data_root/{types 75, ownership 147, migration 358, initializer 331} | 911 | done, 48 rows equal, the proof of R-ROOT-5 passes; called by `polybius -p` |
| 36 | paths.rs 297, logger/service_logger.rs 65, runtime_tools/node_env.rs 20 | 382 | done (paths: 20 rows equal) |

Ported by lane t18, not in this list any more: app/subagent_observation.rs,
zcode_protocol/subagent_session_query.rs, session_transcript.rs.

## The whole-program proof

As a test of the workspace (run 5): `crates/polybius/tests/headless.rs`, 20 tests over the 24
recorded cases, run with `ZC_LANE=t23 ./x test -p polybius --test headless` (about 30 s). Every
fast case runs in scratch directories whose names are 0, 3 and 12 characters longer: no compared
text depends on a path or its length. `server-error` is `#[ignore]` (4 minutes; add
`-- --include-ignored`), `server_error_fast` is its twin. `stream-json` is asserted as different:
exactly the four key paths below differ and the port's parts of the context are the original's
without `skills`; the test fails on the day the case becomes equal. Its server must keep the
connection open and send `date` and no `connection` header: these are in the compared event.

The script, for one case at a time or to see both texts:
`lanes/t23/headless_compare.ts` (record `headless_compare.out`) runs the built `polybius` with the
cases of headless_probe.ts and compares standard output, standard error, exit status and the kinds
of requests. Build first: `ZC_LANE=t23 ./x build -p polybius`; then
`./x js lanes/t23/headless_compare.ts [case]`. All cases take about 5 minutes (server-error alone
4).

State (one pass over all 16 cases, ended 03:57:26 on 2026-12-22): 15 of 16 equal; the sixteenth is
stream-json. Its state after run 3's block a (`./x js lanes/t23/stream_compare.ts [scenario]`, both
programs against one server; then `./x js lanes/t23/request_diff.ts [scenario]` names the
differences of the main request, `scratch/order-<scenario>.txt` has both orders of events):
- R-T23-6 to R-T23-10 are DONE (block a). In the scenarios plain and reason every line is equal in
  text except four values, all fed by the plugin skills: messageCount, contextUsageBreakdown,
  cacheStats.totalMessages, cacheStats.cachedMessages (one message more in the original).
  Where the record has them: headless_probe.out line 16 (the stdout of the case), in it the event
  lines 3 (payload.messageCount 7, here 6), 11 (payload.contextUsageBreakdown: the entry
  `{"source":"skills","chars":4300}` is absent here; system_prompt and system_tool_schemas differ
  too: the prompt's section on `/<skill-name>` appears only with skills, the paths have other
  lengths) and 12 (payload.cacheStats.totalMessages 8, here 7; cachedMessages 5, here 4).
- read: the order of the tool events (R-T23-13).
- Deliberate: the Agent tool's description names this program's agents directory (29 characters).
- this lane's: the official plugins (open, the owner decides). The original seeds them into
  `<data root>/cli/plugins` at every start (app/bundled_plugins.rs, official_plugin_*.rs,
  plugins.rs) and the skills of the enabled ones make the `skills` part (4,300 characters) of
  contextUsageBreakdown and one more message; with R-T23-10 this explains messageCount 5 instead
  of 7 and cacheStats. Seen on disk in scratch/orig-*-stream-json/home. NOT the cause: the
  bundled skill pack (app/bundled_skills.rs), whose one skill `dynamic-workflows` is hidden while
  workflows are disabled (read, not probed). Both need the original's plugin and skill files as
  assets of this program: a decision and new files, so a request.

Resume root cause found by the proof (fixed): a resumed runtime starts without a model
(runtime_config.rs) and the session's own choice must be bound first
(`read_session_model_selection`, then `set_session_model_selection`).

## Block a (run 3): the wire form of the event stream

Run 2's three half-done files were checked against the records and kept, with these corrections:
turn.rs (two doc comments at the wrong function; its row test failed because its probe gave an
`intent` without the required fields: probe corrected), telemetry/index.rs (one field order cannot
hold: see below), session_events.rs (kept as it was, plus a test over the 16 recorded rows).

- Network status events (zc-contracts model/index.rs): the original's literal at each construction
  site has its own order. `ModelNetworkStatusEvent::wire_keys` picks it from facts of the event:
  a completed event with `streamOutputCommitted` is the stream runner's; the two messages of
  "empty completion" and "consumer closed" name their sites. 76 recorded events (25 cases) are
  equal as text. `key_orders.ts` prints the orders of the record.
- `modelCall` (telemetry/index.rs): the caller's order, named by the operation: agent step,
  compaction, all others. Recorded for five callers. Read, not probed: `runtimeSurface`,
  `previousLogicalCallId` outside a compaction.
- PermissionUpdate: behavior, rules, type; the workaround in permission_options.rs is gone.
  OPEN (read, not probed): Bash's own rules are written `ruleContent, toolName` in the original
  (bash-command-permission-policy.ts), every other site writes `toolName, ruleContent`; the port
  writes the second for all.
- NodeContextSourceAdapter ported in full (zc-adapters context/index.rs): 36 recorded cases equal.
  create_app.rs uses it when the options bring no port (original lines 756 and 757).
- The Bash shell is settled at the first user execution (create-app.ts lines 452 to 466 and 537),
  so the prompt names the shell; still in the stand-in bootstrap_loader.rs, moves with it.
- Tests that asserted a wrong form and were corrected: `permission_update_serializes_type_first`
  (now `..._type_last`; the original's line: event_mapper_probe.out, row `session-updates`).

What the ported context source returns, for the same inputs, against the chat screen's stand-in
(`ScreenContextSource`, chat_runtime.rs; lane t18's, not touched): it detects cwd, platform, shell,
`linux <release> <arch>`, the git facts, the project context and the date itself; the stand-in
returns only what it was given (`unknown` for each fact when it was given none, no project
context, the request's date).

TRAP: `./x test -p polybius runtime_loop` runs 0 tests and says ok (the word filters test names).
The right form is `./x test -p polybius --test runtime_loop --test runtime_screen`.

Block a2 (run 3):
- R-T23-11 DONE: zc-core runtime/methods/tools.rs leaves `display` out of `tool_call_scheduled`
  when there is none (the original's line: stream_compare.out, scenario read, line 14).
- R-T23-14 DONE, the failed turn on HTTP errors. The classification was right; the error's `cause`
  was lost. Now `ModelProtocolError::cause` (zc-contracts model/index.rs; boxed, because clippy
  limits the size of an `Err` type) is filled by `to_protocol_error` (zc-adapters
  model/runner.rs) and becomes the thrown error's cause in `thrown_cause` (zc-core
  runtime/types.rs). failure_classifier.rs needed no change. Proof: `stream_compare.ts http`,
  the whole `error` of `turn.failed` for 400, 401, 403, 404, 429 and 500 with a full error body, a
  message only and no body: 18 of 18 equal (http_errors.out).
  Deviations: `error.stack` has no counterpart (left out by name in the comparison); a cause keeps
  name, message, code (its `providerCode` first), context and its own cause, no other property.
- R-T23-13 OPEN, see the next section.
- R-T23-15 OPEN (a request: the file is in no list of this lane):
  crates/zc-contracts/src/events/stream_recovery_events.rs line 102, `StreamingToolLedgerPayload`:
  the fields read_only, destructive, concurrent_safe, side_effect_scope move to the front, before
  attempt_id. The original spreads them first (core/src/runtime/helpers/streaming-tool-ledger.ts
  lines 66 to 81, the only site; recorded: stream_compare.out, scenario write-refused, lines 16,
  18, 19, 24).

What `stream_compare.ts` still reports beside the four plugin values, per scenario: plain, reason,
attach nothing; retry the jitter of the retry delay (12 against 14 ms, two paths, noise);
bad-request `error.stack`; write-refused the key order of R-T23-15 and random part ids (noise);
read R-T23-13 (168 paths, because lines are compared by position) and R-T23-15.

## R-T23-13: the order of one tool call during the stream (not started, for run 4)

- Original: core/src/runtime/methods/streaming-tool-coordinator.ts, `accept` line 122,
  `executeDuringStream` line 254, scheduled events line 301, `tool_queued` line 311,
  `executeTools` line 316, `onBatchStart` line 324, `tool_started` line 353. Called from
  runtime/methods/model.ts line 421, inside the loop over the stream, after the `tool_call` event
  was written and drained.
- Port: crates/zc-core/src/runtime/methods/streaming_tool_coordinator.rs, `accept` line 416 spawns
  a thread (line 451) for ALL of `execute_during_stream` (line 831).
- Recorded order (stream_compare.out, scenario read, lines 13 to 20; read_order_original.out):
  tool_call_closed, scheduled, finish, tool_queued, tool_started, model_request_completed,
  started, session.updated.
- IS IT FIXED? In what was measured, yes: 20 of 20 runs with the call and the finish in one burst
  and 20 of 20 with the finish chunk 150 ms after the call (read_order_original_slow.out) give
  this one order. So it is to be reproduced by construction, not allowed for in the comparison.
  The port gave 4 orders in 20 runs (burst) and 6 in 20 (slow), never this one.
  (`./x js lanes/t23/stream_compare.ts order original|polybius 20 [slow]`.)
  NOT measured: two tool calls in one stream, text after the call, a tool that needs an approval.
  Record those before choosing a design.
- What moves: lines 836 to 908 (name check, pending part, tool_call_closed, schedule, scheduled
  events) run in `accept`, on the stream's thread. An error there is logged and settles the slot
  with None, as the thread does today (lines 464 to 481).
- That alone does not fix the rest: `finish` must come before tool_queued, and tool_queued and
  tool_started before model_request_completed. A second hand-over is needed there. An idea, not
  tried: the thread waits until the stream's thread has written its next streaming event, and the
  stream's thread waits for tool_started before it reads on. tool_started is written in
  `on_batch_start` inside `execute_tools`; every wait must also end on cancel, on an error of the
  tool and on the end of the stream, or a turn hangs.
- Watch: `lock(&inner.events)` is held while a ledger update is written; do not wait under it.

State of the 16 cases after block a (headless_compare.ts, whole pass): 15 equal; stream-json has 4
differences, all from the plugin skills. runtime_loop 34 passed; runtime_screen 53 passed, 0
failed. An earlier run of runtime_screen in this block gave 49 passed, 2 failed while lane t18 was
editing: a_session_saved_with_the_older_count_continues_on_both_paths (its new, uncommitted test)
and a_background_subagent_and_its_notice_on_both_paths (passed alone right after; cause not found).

## File states: run 1's ten files, audited by run 2 against the TypeScript

| file | verdict | what is missing or was wrong |
|---|---|---|
| zc-cli arguments.rs | was WRONG, corrected | `--=x`, letters of a group (printed without the dash), the example of an ambiguous long option, a rule value with a line break. Now 69 of 69 recorded rows are equal |
| zc-cli workflow_mode.rs | complete | 8 of 8 recorded values equal |
| zc-cli cwd.rs | complete | its five expected values are read from the source, not probed |
| zc-cli runtime_event_subscriber.rs | complete | typed runtime, so `readRuntimeFunction` has no counterpart; no test |
| zc-cli headless_workflow.rs | partial | an event line is printed with serde's text, not with JSON.stringify's rules; the `sleep` seam is missing; expected values not probed |
| zc-cli provider_runtime_env.rs | partial | `createCliProviderRefreshReporter` and the branch that looks for the file beside the entry are missing |
| zc-cli bootstrap_loader.rs | STAND-IN | `create_zcode_app` is a shortened createZCodeApp; it also passes the exec output directory as the CLI storage root (the original derives all paths from `config.storage.dir`) |
| zc-bootstrap app/process_provider_registry_runtime.rs | partial | the account parts are banned by the owner; the refresh callbacks and `parseProcessAccountProviderConfigSnapshot` are missing; no test |
| zc-bootstrap app/session_store.rs | partial | the app-server's opening (`openStartupZCodeProtocolSessionStore`) and the startup timer are missing |
| zc-bootstrap sessions.rs | complete | takes the configuration result instead of calling createConfig; no test |

## Counts

Before run 2's first edit (run 1's tests included): zc-cli 8 passed, zc-bootstrap 13 passed,
zc-services 0, no failure.
At the checkpoint: zc-cli 25, zc-bootstrap 17, zc-services 7, no failure; `mine` 0 errors and 0
warnings, clippy-mine exit 0, fmt-mine exit 0.
Run 3, shared crates (before run 2's first edit | with its three half-done files | after block a):
zc-adapters 263 | 263 | 264, zc-contracts 314 | 314 | 316, zc-core 899 | 899 and 1 failed | 900.
zc-bootstrap 21, zc-cli 25, zc-services 7. No failure after block a.
After block a2: zc-core 901, the others as after block a, no failure; runtime_loop 34 and
runtime_screen 53 passed, 0 failed; mine 0 and 0, clippy-mine exit 0, fmt-mine exit 0.

Run 6: zc-core 901 before, 908 after item 0; zc-cli 27 before (run 5's count), 29 after the command
center; headless.rs 19 passed and 1 ignored before, 20 and 1 after item 1, 21 and 1 after `/goal`;
zc-bootstrap 26 before (run 5's count) and after. No failure at the end.

Run 5, before its first edit: zc-cli 25, zc-bootstrap 21, zc-services 7, no failure. After item 1:
the same crates untouched; polybius has the new test file headless.rs with 15 tests. After item
2's first block: zc-bootstrap 26, zc-cli 27, headless.rs 20 tests. zc-adapters before its first
edit: 264.

## Refused by a hook

- Run 5: one read-only `ls` of cargo's scratch directory under target/t23, because its path has a
  component named like the forbidden temporary directory.

- Run 3: one `cp` of a record into lanes/t23/scratch/ (same rule).

- Run 2: one shell redirection into lanes/t23/scratch/ (files are written with the Write tool only).
