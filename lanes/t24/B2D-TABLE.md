# The ten places left after B2d (lanes/t23/STATUS.md, "LEFT AFTER B2d")

Read by hand from the source files; nothing was run. "Engine text" is the message of the
SyntaxError that JSON.parse (or response.json()) throws. Rust paths are under crates/, original
paths under the original's root (ap/ = apps/zcode-cli/packages/). "Record" is a search of
lanes/**/*.out for a distinctive part of the message.

| # | Rust file:line | original file:line | what the original shows, user or model | record under lanes/ |
|---|---|---|---|---|
| 1 | zc-net/src/fetch.rs:176 ("the response body is not valid JSON: {err}") | no file of its own: response.json() of the runtime. Two ported callers, below | by caller: 1a, 1b | - |
| 1a | zc-adapters/src/mcp/oauth_refresh.rs:501 | @modelcontextprotocol/client 2.0.0 dist/index.mjs:1008 (status text "HTTP {status} trying to load well-known OAuth metadata" at 1006) | the SyntaxError leaves the function uncaught there: the engine text with nothing around it. What the MCP layer above prints was not traced | none for this text |
| 1b | zc-shared/src/help_app_config.rs:291 | packages/shared/src/helpAppConfig.ts:93 (rethrown at 102) | rethrown as is. No caller of createHelpAppConfigReader found in ap/*/src or packages/services/src, and none in the port: nothing shows it today | none ("Help config") |
| - | polybius/src/chat_client.rs:656 | none: the port's own chat screen ("{url} did not answer with JSON: {err}") | not applicable | - |
| 2 | zc-shared/src/workspace_hook_mutation.rs:223 | packages/shared/src/workspace-hook-mutation.ts:83 (catch 84 to 91) | NOT SHOWN: WorkspaceHookMutationError "workspace_hooks_config_unreadable", message "Workspace Hook config could not be read"; the engine text is only its cause. ap/bootstrap/src/app/workspace-hook-review-controller.ts passes error.message (no cause) to telemetry and answers with the reason code | rows with the code: t23/hook_review_controller_probe.out, t23/hook_review_telemetry_probe.out |
| 3 | zc-shared/src/workspace_hook_config.rs:683 | packages/shared/src/workspace-hook-config.ts:260 (caught at 271 into errors[]) | NOT SHOWN by the two ported readers: ap/bootstrap/src/workspace-hook-trust-cli.ts:200 prints "Unable to read Workspace Hook config: {path}"; ap/bootstrap/src/app/workspace-hook-review-mutation.ts:83 to 86 prints "Workspace Hook config could not be read: {basename}" with the error as cause. packages/services/src/hooks/hooksService.ts:244 also reads it (no ledger row, not traced) | t23/hook_trust_probe.out, case "config-not-json" (path only) |
| 4 | zc-shared/src/sqlite_migrations/restore.rs:67 | packages/shared/src/sqlite-migrations/restore.ts:27 | NOTHING in the product: restore() is exported by the migrations port and no caller was found in ap/{adapters,bootstrap,cli}/src or packages/services/src (contract.test.ts calls it) | none |
| 5 | zc-provider-node/src/zcode_builtin_download.rs:259 | packages/provider-node/src/zcode-builtin-download.ts:112 | NOT SHOWN: the catch at 61 to 75 turns it into "ZCode Built-in {stage}: invalid response". The port does the same (zcode_builtin_download.rs:193, Failure::Other). No change is due | none with this text |
| 6 | zc-adapters/src/storage/fs_fault_injection.rs:263 | ap/adapters/src/storage/fs-fault-injection.ts:115 (message 117 to 121) | SHOWN: "Invalid ZCODE_E2E_FS_FAULTS: {engine text}". Only with the variable set and ZCODE_ENV=test or ZCODE_E2E_FS_FAULTS_ALLOW=1 (line 207); thrown at the first storage call that asks for the injector | none |
| 7 | zc-adapters/src/storage/session_store/json.rs:40 (decode_json) | ap/adapters/src/storage/session-store/json.ts:6 | SyntaxError with the engine text alone; decodeJson adds nothing and does not catch. 19 uses of decodeJson under storage/; which of them reach the user or the model was not traced | none found |
| 8 | zc-adapters/src/storage/session_store/json.rs:47 (parse_json) | direct JSON.parse calls of the session store: 14 lines with JSON.parse under session-store/ (json.ts:6 among them) | the same as 7 for a call that does not catch; the 14 were not read one by one | none found |
| 9 | zc-adapters/src/workflow/index.rs:528 (json_parse) | ap/adapters/src/workflow/index.ts:258 (readJson) and 272 (readJsonLines) | only ENOENT is caught: the SyntaxError with the engine text alone goes to the caller of the store (readers: list, events in ap/core/src/workflow/expert/runtime.ts). The text the model finally sees was not traced | t20/workflow_probe.out "def broken": the NAME SyntaxError only, no message |
| 10 | zc-adapters/src/mailbox/index.rs:126 | ap/adapters/src/mailbox/index.ts:68 (parseEnvelope) | SyntaxError with the engine text alone, out of drainUnread, which ap/core/src/hooks/session-mailbox.ts calls inside a hook callback (events UserPromptSubmit, PostToolUse, Stop). What the hook runner shows for a callback that throws was not traced | t20/mailbox_probe.out "bad json": the NAME SyntaxError only, no message |

## Summary (by hand from the table)

- No change to a visible text is due: places 2, 3, 4, 5 (the engine text is never shown, or
  nothing calls the function).
- The original shows the engine text: place 6 (a test hook).
- The engine text leaves the function, the last step to the screen or the model is not traced:
  places 1a, 7, 8, 9, 10.
- 1b has no caller today.
- No record holds the message text for any of the ten.

# Run 2: does a user or the model see the engine text (places 1a, 7 to 10)

## Method

- tools/callers.c scans the src directories under apps/zcode-cli/packages and packages of the
  original (4,828 files; test directories and .test. files left out) for every use of a name, and
  records the named function that holds it, the receiver, and the nearest try whose catch keeps
  the error (a try with only finally, or a catch that rethrows the caught value on every path, is
  passed over). Run: tcc -Wall -Werror -run tools/callers.c ORIGINAL_ROOT callers-all.tsv NAMES
- tools/chains.awk walks those rows upward from the function of the place, breadth first, at most
  four links, each function once, by its shortest chain. An END is a distinct place where a walk
  stops. The receiver rule that decides which same-named call belongs to which function is in
  the head of the script. It is a RULE: a method called through an object whose name is shorter
  than 14 characters is not accepted outside its file (end "no caller accepted").
- Every catch block that ends a chain was read; verdicts in catch-verdicts.tsv (two of them
  assigned by an identical pattern, marked there). tools/ends.awk joins them.
- roots-7-8.tsv, chains-7-8.tsv (every chain, link by link, file and line), ends-7-8.tsv.
- The links are greps with the holder found by the tool; they were NOT checked by reading, except
  where a slice that was read shows the call itself (read-session-context.ts:67,
  workflow-driver-transcript.ts:80, scheduler.ts:422, assistant-feedback-persistence.ts:66,
  highspeed-metrics-persistence.ts:124).

## Place 7, decodeJson (19 call sites under storage/session-store)

135 ends: SHOWN 1, TO THE MODEL 1, LOGGED ONLY 4, SWALLOWED 3, NOT FOLLOWED after four links 123,
NOT FOLLOWED (no caller accepted by name) 3. (Checkpoint 1 said 130 and 118: a later repair of
two rules of the tools, a variable that bears a function's name is no caller and a second mention
on one line is no longer dropped, added five unfollowed ends.)

| end | chain from decodeJson upward (file:line of the last link) |
|---|---|
| TO THE MODEL | decodeSessionRow, sessions getSession, store getSession, ReadSessionContext handler: core/src/tool/handlers/read-session-context.ts:67, catch at 78, line 90 puts the message into the tool output; core/src/session-context/read-session-context.ts:108 writes "Error: ..." into the tool result |
| SHOWN | decodeActor, getActor, ensureSession: dynamic-workflow/src/engine/scheduler.ts:422, line 432 "Failed to create the subagent session: ..." on the workflow node |
| LOGGED ONLY | session-row and journal chains: v4-bridge.ts:1561, project-memory-dream.ts:114, dynamic-workflow-run-reconcile.ts:73, workflow-driver-transcript.ts:118 |
| SWALLOWED | persisted-remote-session-path-repair.ts:117; permission-flow.ts:65 and permission-rules-persistence.ts:94 (fixed message; the text stays in error.detail) |

VERDICT, place 7: YES, the model can see the engine text (ReadSessionContext on a session row whose
JSON does not parse), and a user can (a workflow node's failure). The text is that of a damaged
database row: the program itself writes these columns with JSON.stringify.

## Place 8, the 14 JSON.parse call sites of the session store

Ends per site from ends-7-8.tsv: S shown, M to the model, L logged only, W swallowed, P a catch
that passes this error on (not walked further), F not followed after four links, C no caller
accepted. Paths under adapters/src/storage/session-store/.

| # | call site (function) | S | M | L | W | P | F | C | end |
|---|---|---|---|---|---|---|---|---|---|
| 1 | json.ts:6 (decodeJson) | 1 | 1 | 4 | 3 | 0 | 123 | 3 | place 7 |
| 2 | codecs.ts:86 (decodeMessageRow) | 5 | 1 | 5 | 0 | 1 | 43 | 12 | SHOWN and TO THE MODEL |
| 3 | codecs.ts:119 (decodePartRow) | 5 | 1 | 5 | 0 | 1 | 43 | 12 | SHOWN and TO THE MODEL |
| 4 | codecs.ts:161 (decodeSessionEntryRow) | 0 | 0 | 8 | 0 | 1 | 30 | 2 | logged where it is caught |
| 5 | repositories/dwf-journal-artifacts.ts:139 (listArtifactItems) | 0 | 0 | 0 | 0 | 0 | 2 | 0 | NOT FOLLOWED FURTHER |
| 6 | repositories/dwf-journal-codecs.ts:352 (decodeRunMetadata) | 0 | 0 | 1 | 0 | 0 | 27 | 6 | logged once, rest NOT FOLLOWED |
| 7 | repositories/dwf-journal-codecs.ts:363 (decodeRun) | 0 | 0 | 1 | 0 | 0 | 14 | 10 | logged once, rest NOT FOLLOWED |
| 8 | repositories/dwf-journal-codecs.ts:416 (decodeNode) | 0 | 0 | 1 | 0 | 0 | 12 | 5 | logged once, rest NOT FOLLOWED |
| 9 | repositories/dwf-journal-codecs.ts:439 (decodeEvent) | 0 | 0 | 0 | 0 | 0 | 15 | 2 | NOT FOLLOWED FURTHER |
| 10 | repositories/dwf-journal-fields.ts:143 (listArtifactFieldItems) | 0 | 0 | 0 | 0 | 0 | 1 | 0 | NOT FOLLOWED FURTHER |
| 11 | repositories/messages.ts:196 (copyLegacyMembers) | 1 | 0 | 3 | 3 | 0 | 28 | 0 | SHOWN (turn failure) |
| 12 | repositories/permission-full-access.ts:38 (commitPermissionFullAccess) | 0 | 0 | 0 | 0 | 0 | 0 | 1 | NOT FOLLOWED (rolled back and thrown on) |
| 13 | repositories/session-inputs.ts:82 (decodePayload) | 0 | 0 | 0 | 1 | 0 | 0 | 0 | SWALLOWED at 89: returns { text: "" } |
| 14 | repositories/script-workflow-codecs.ts:109 (decodeDefinition) | 0 | 0 | 0 | 0 | 0 | 1 | 0 | NOT FOLLOWED FURTHER |

Witnesses for sites 2 and 3 (catch blocks read): core/src/runtime/methods/turn.ts:964 and
rewind.ts:155 make a turn failure whose payload takes the cause's message
(runtime/helpers/turn-errors.ts:120, errors/error-payload.ts:276: the wrapper's text is not the
primary one); tui/src/app-subagents.ts:110 sets the screen's error to it; ReadSessionContext
(read-session-context.ts:75, the same catch as line 67) puts it into the tool result.

VERDICT, place 8: YES for the message and part rows (sites 2, 3, and 1), for a user and for the
model. Site 13 NO. Sites 5 to 10, 12, 14 (the workflow journal, the script-workflow definition,
the full-access commit): NOT ESTABLISHED, no chain that shows the text was found within the rule.

## Place 9, workflow store (adapters/src/workflow/index.ts, readJson and readJsonLines)

16 ends (ends-9-10.tsv, chains-9-10.tsv): SHOWN 1, NOT FOLLOWED (no caller accepted) 15. No chain
reached four links: each stops at a function that is called through an object (the facade and
method tables of bootstrap/src/app, the methods of core/src/workflow/expert/runtime.ts).

- SHOWN: readRun, continueRun, startBackground: core/src/workflow/expert/runtime.ts:66, the
  .catch at line 70 appends the event run_failed with message = the error text.
- By hand, one link past the table: cli/src/command-center/handlers/expert.ts:29 calls
  app.expertWorkflowStatus and line 68 app.resumeExpertWorkflow with no catch of their own; what
  the command center prints for a rejected command was NOT FOLLOWED.

VERDICT, place 9: a user can see the engine text (a background expert run that fails on a damaged
file records it as the run's failure message). No chain to the model was found.

## Place 10, mailbox (adapters/src/mailbox/index.ts, parseEnvelope)

The walk: parseEnvelope, drainUnread, createSessionMailboxHookRegistrations,
createRuntimeHookRunner, then no caller: the function is run as a registered hook callback.
Followed by hand: core/src/hooks/runner.ts:211 catches a callback that throws, emits the session
event HookRunFailed with errorMessage (line 228) and logs a warning (line 234). The mailbox
registration says clientVisible: false (session-mailbox.ts:48), and
bootstrap/src/zcode-protocol-v4/product-projection.ts:1634 drops such a hook's events.

VERDICT, place 10: LOGGED ONLY. The client of the v4 protocol does not get it, and nothing in the
lines read hands it to the model. Other readers of the raw session event were not looked for.

## Place 1a, OAuth discovery (the SyntaxError inside @modelcontextprotocol/client)

One end: resolveAsMetadata (adapters/src/mcp/oauth-refresh.ts:244, calls
discoverOAuthServerInfo) is called at line 120 inside a try; the catch at 121 gives failSoft
(227 to 236): the old access token is returned, or an error with the fixed text "MCP server
{name} OAuth token refresh failed temporarily" and the SyntaxError only as cause
(oauth-errors.ts:66 to 72). SWALLOWED.

VERDICT, place 1a: NO on the refresh path. Not checked: the library's own call path from
discoverOAuthServerInfo down to dist/index.mjs:1008 (the library is not on disk here, the line is
run 1's), and whether anything prints an error's cause.

## The five places

| place | ends | SHOWN | TO MODEL | LOGGED | SWALLOWED | PASSED ON | NOT FOLLOWED 4 links | NO CALLER | can a user or the model see the engine text |
|---|---|---|---|---|---|---|---|---|---|
| 1a | 1 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | no (on the refresh path) |
| 7 | 135 | 1 | 1 | 4 | 3 | 0 | 123 | 3 | yes, both |
| 8 | 310 | 11 | 2 | 24 | 4 | 3 | 216 | 50 | yes, both (message and part rows) |
| 9 | 16 | 1 | 0 | 0 | 0 | 0 | 0 | 15 | a user yes; model: none found |
| 10 | 1 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | no (log and a hidden hook event) |

Place 8 is the sum over its 13 sites other than json.ts:6, so an end that several sites share is
counted once for each. Place 10's one end is by hand (the tool says: no caller).
What this means for the port: at 7, 8 and 9 the difference of wording is visible, but only for a
database row or a workflow file that no longer parses; the program writes them itself.
