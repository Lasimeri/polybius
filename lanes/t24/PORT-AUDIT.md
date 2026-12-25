# Audit of the files that count as ported, BY NAMES

Written by lanes/t24/tools/audit.c; state of the working tree taken once at commit 7b45f04. The rules stand in the head of the tool. **A name found proves no body; a name missing may be a rename.**

## The check by reading (how far the table may be trusted)

Verdicts from lanes/t24/tools/audit-verdicts.tsv; sample rule: every Nth row of the class by path (N = rows / sample size).

- GAPS, 20 names looked up: NOT PORTED 3, RENAMED 6, FOLDED 5, NOT NEEDED 6. A missing name of this table was truly not ported in 3 of 20.
- BY-NAMES-WHOLE, 10 items looked at: BODY 10, STUB 0.
- So a GAPS row is a CANDIDATE, not a finding: read it before ordering work. NOT NEEDED includes what the owner banned. Only the first missing name of each sampled file was looked up, and one item of each whole file: the other names and bodies of those files are not checked.
- Known false alarm of the rule, counted by the tool: 16 of the missing names stand in their own Rust file as an item of ANOTHER kind (a module for an object of constants, a struct for a component or a hook).
- Verdicts whose row or name is no longer in the sample of this state: 0.

| class | original | name | verdict | Rust name or place | reading |
|---|---|---|---|---|---|
| GAPS | apps/zcode-cli/packages/adapters/src/auth/bigmodel-oauth.ts | BigmodelOAuthError | NOT-NEEDED | - | banned account code: the Rust file is three comment lines that say so |
| GAPS | apps/zcode-cli/packages/adapters/src/browser/executable.ts | loadPlaywrightChromium | NOT-PORTED | - | the header says NOT WHOLE and names it |
| GAPS | apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-lifecycle.ts | NodeExecutionAdapterLifecycle | FOLDED | NodeExecutionAdapterBase | the class's operations are methods on the base adapter (header and use lines) |
| GAPS | apps/zcode-cli/packages/adapters/src/fs/index.ts | setRipgrepWorkerFactoryForTests | NOT-NEEDED | - | a test hook for a worker; the engine here is the rg program as a child |
| GAPS | apps/zcode-cli/packages/adapters/src/plugins/github-archive-source.ts | GitHubArchiveRequiresGitError | FOLDED | PluginErrorKind::GitHubArchiveRequiresGit | the header names the variant |
| GAPS | apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts | resolveOfficialPluginNameByHostMcpServerName | NOT-PORTED | - | a lookup of the original used by zcode-protocol/process-child-processes.ts; no such lookup found under crates/ |
| GAPS | apps/zcode-cli/packages/cli/src/bootstrap-loader.ts | loadBootstrapModule | NOT-NEEDED | - | a lazy import; the crate is linked |
| GAPS | apps/zcode-cli/packages/cli/src/runtime-event-subscriber.ts | readRuntimeFunction | NOT-NEEDED | - | reads a method from an unknown object; the runtime here is typed |
| GAPS | apps/zcode-cli/packages/contracts/src/interfaces/off-peak.port.ts | isOffPeakQuotaFailure | NOT-NEEDED | - | banned account feature (off-peak): the header says the predicates are left out |
| GAPS | apps/zcode-cli/packages/core/src/agent/read-file-state-hydrator.ts | hydrateReadFileStateFromSession | RENAMED | hydrate_read_file_state | the doc comment names the original |
| GAPS | apps/zcode-cli/packages/core/src/repl/node-repl-runtime-helpers.ts | createReplRequire | FOLDED | the bun child's text in executors.rs | the header says it is written new in JavaScript there (not read) |
| GAPS | apps/zcode-cli/packages/core/src/session-context/read-session-context.ts | buildSessionContextMaterial | NOT-PORTED | - | the header says Not ported yet |
| GAPS | apps/zcode-cli/packages/core/src/tool/handlers/fill-workflow-hole-resolve.ts | FILL_WORKFLOW_HOLE_ERROR_CODE | RENAMED | mod fill_workflow_hole_error_code | an object of constants became a module |
| GAPS | apps/zcode-cli/packages/core/src/tool/path-normalization.ts | getToolPathApi | FOLDED | posix_normalize and its siblings | only the POSIX case is kept, so no selector |
| GAPS | apps/zcode-cli/packages/tui/src/app-input-pane.tsx | inputPaneContainerStyle | FOLDED | InputPaneView | a React style object; the header maps the element tree to a view (header read only) |
| GAPS | apps/zcode-cli/packages/tui/src/app-mode.ts | useTuiModeSwitcher | RENAMED | switch_tui_mode | the header states it |
| GAPS | apps/zcode-cli/packages/tui/src/app-shiki-diff-view.tsx | ShikiDiffView | RENAMED | struct ShikiDiffView | a function component became a struct |
| GAPS | apps/zcode-cli/packages/tui/src/app-theme-sync.ts | useTuiThemeSync | RENAMED | struct TuiThemeSync | a hook became a struct |
| GAPS | apps/zcode-cli/packages/tui/src/theme/defaults.ts | BUILTIN_TUI_THEMES | RENAMED | builtin_tui_theme | a table became a function over the mode |
| GAPS | packages/shared/src/highspeed.ts | resolveHighspeedProviderId | NOT-NEEDED | - | banned account feature: the header says the helpers are not ported |
| WHOLE | apps/zcode-cli/packages/adapters/src/auth/browser.ts | openUrlInBrowser | BODY | open_url_in_browser | body read |
| WHOLE | apps/zcode-cli/packages/adapters/src/model/workflow-model-failure-policy.ts | resolveWorkflowModelFailurePolicy | BODY | resolve_workflow_model_failure_policy | body read, first 30 lines |
| WHOLE | apps/zcode-cli/packages/cli/src/command-center/handlers/locale.ts | handleLocaleCommand | BODY | handle_locale_command | body read, first 30 lines |
| WHOLE | apps/zcode-cli/packages/core/src/agent/tool-search-hydration.ts | hydrateToolSearchContent | BODY | hydrate_tool_search_content | body read |
| WHOLE | apps/zcode-cli/packages/core/src/runtime/helpers/provider-request-messages.ts | buildProviderRequestMessages | BODY | build_provider_request_messages | body read, first 40 lines |
| WHOLE | apps/zcode-cli/packages/core/src/runtime/types.ts | INLINE_TEXT_ATTACHMENT_MAX_BYTES | BODY | same | a constant with its value |
| WHOLE | apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run-format.ts | formatGetWorkflowRunModelContent | BODY | format_get_workflow_run_model_content | body read |
| WHOLE | apps/zcode-cli/packages/node-repl-host/src/cua-broker.ts | createNodeReplCuaBroker | BODY | create_node_repl_cua_broker | body read |
| WHOLE | packages/shared/src/background-bash-output.ts | BACKGROUND_BASH_OUTPUT_MAX_BYTES | BODY | same | a constant with its value |
| WHOLE | packages/shared/src/skill-sync.ts | SKILL_SYNC_SIZE_LIMIT_ERROR_CODE | BODY | same | a constant with its value |

## Sums

Rows: 1458 files, 285057 lines of the original, 619276 lines of Rust. A file can carry several classes (BY-NAMES-WHOLE, MOVED, GAPS, TYPES-ONLY exclude each other).

Files / lines of the original.

| crate | all | BY-NAMES-WHOLE | MOVED | GAPS | TYPES-ONLY | THIN | HEADER-OPEN |
|---|---|---|---|---|---|---|---|
| zc-adapters | 212 / 54823 | 178 / 44472 | 0 / 0 | 24 / 9986 | 10 / 365 | 1 / 200 | 50 / 19435 |
| zc-bootstrap | 67 / 15474 | 57 / 10738 | 0 / 0 | 6 / 3783 | 4 / 953 | 0 / 0 | 12 / 5353 |
| zc-cli | 53 / 7409 | 40 / 5746 | 0 / 0 | 7 / 882 | 6 / 781 | 0 / 0 | 8 / 1922 |
| zc-contracts | 117 / 23039 | 85 / 18059 | 0 / 0 | 8 / 3209 | 24 / 1771 | 1 / 133 | 7 / 2084 |
| zc-core | 550 / 105324 | 494 / 96275 | 1 / 295 | 21 / 5763 | 34 / 2991 | 7 / 2185 | 91 / 29045 |
| zc-cua | 4 / 64 | 4 / 64 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| zc-i18n | 6 / 1512 | 5 / 1208 | 0 / 0 | 0 / 0 | 1 / 304 | 0 / 0 | 1 / 85 |
| zc-node-repl-host | 6 / 893 | 6 / 893 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| zc-option-map | 8 / 867 | 7 / 862 | 0 / 0 | 0 / 0 | 1 / 5 | 0 / 0 | 0 / 0 |
| zc-provider | 24 / 4983 | 20 / 4931 | 0 / 0 | 0 / 0 | 4 / 52 | 0 / 0 | 0 / 0 |
| zc-provider-node | 18 / 2158 | 17 / 2143 | 0 / 0 | 0 / 0 | 1 / 15 | 0 / 0 | 1 / 151 |
| zc-services | 7 / 1292 | 5 / 886 | 0 / 0 | 1 / 331 | 1 / 75 | 0 / 0 | 1 / 75 |
| zc-shared | 294 / 53361 | 256 / 45672 | 0 / 0 | 7 / 4400 | 31 / 3289 | 3 / 922 | 19 / 4101 |
| zc-shared-types | 1 / 51 | 0 / 0 | 0 / 0 | 0 / 0 | 1 / 51 | 0 / 0 | 0 / 0 |
| zc-tui | 91 / 13807 | 61 / 9142 | 0 / 0 | 26 / 4176 | 4 / 489 | 0 / 0 | 6 / 1297 |
| ALL | 1458 / 285057 | 1235 / 241091 | 1 / 295 | 100 / 32530 | 122 / 11141 | 12 / 3440 | 196 / 63548 |

Exports of the original in these files: 6392 value names, 4326 type names, 1775 re-exports, 0 unnamed defaults.
Value names: 6158 found pub in the file, 1 private, 2 as a method, 37 as a Rust type (the original's `const X` beside `type X`), 5 only elsewhere, 189 nowhere (of these 9 end in `Schema`, and 3 have an item of that name in another crate the file does not `use`).
Rows whose original path matches the banned rule of census.c (`path_banned`): 3, of them GAPS 2 with 4 of the missing names. A match says the path is of an account or provider subject, not that the file is banned.
Macro words outside tests in the Rust files of the rows: todo! 0, unimplemented! 0, unreachable! 3; empty fn bodies 25.
TYPES-ONLY files whose original has unexported top-level values (the audit does not see into these): 1.

Ratio Rust code lines / original lines, files with value exports. Rust code lines: newlines up to the first test module written in the file (`#[cfg(test)]` and `mod NAME {` at column 0); comments count on both sides. THIN_SHARE = 0.50: see the two bins beside it in the table.

| ratio below | files |
|---|---|
| 0.10 | 8 |
| 0.20 | 8 |
| 0.30 | 5 |
| 0.40 | 5 |
| 0.50 | 2 |
| 0.60 | 5 |
| 0.70 | 10 |
| 0.80 | 14 |
| 0.90 | 15 |
| 1.00 | 26 |
| 1.25 | 148 |
| 1.50 | 237 |
| 2.00 | 425 |
| above | 428 |

## The forty files with the most value exports found nowhere (of 100 GAPS files)

1. apps/zcode-cli/packages/contracts/src/tools/target.ts: 19 of 45 (Rust 736 of 437 lines): TargetStatusSchema, TargetTokenBudgetSchema, TargetObjectiveSchema, SessionTargetSchema, TargetReadInputSchema, TargetReadInputJsonSchema, TargetReadOutputSchema, TargetReadOutputJsonSchema, TargetCompletionVerificationOutputSchema, normalizeTargetObjective, formatTargetStateForModel, formatTargetContinuationPrompt, formatTargetCompletionVerificationPrompt, formatTargetCompletionVerificationFailurePrompt, formatTargetCompletionVerificationPassedContent, parseTargetCompletionVerificationText, failedTargetCompletionVerification, failOpenTargetCompletionVerification, escapeTargetPromptText
2. apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts: 10 of 14 (Rust 109 of 341 lines): projectToolReferenceContent, OFFICIAL_CUA_TEXT_TRUNCATION_MARKER, OFFICIAL_CUA_FRAME_CONTRACT_ERROR_CODE, OfficialCuaFrameContractError, projectOfficialCuaStructuredContent, appendHookWithoutReorderingStructuredContent, appendHookToStringContent, appendHookToPersistedArtifactPreview, projectHookAugmentedModelContent, isPersistedArtifactPreview
3. apps/zcode-cli/packages/contracts/src/compact/index.ts: 9 of 20 (Rust 788 of 353 lines): CompactTrigger, MicrocompactTrigger, MicrocompactStrategy, CompactPhase, CompactReason, CompactStatus, CompactTimelineStatus, CompactTimelineDisplay, CompactFailureReason
4. packages/shared/src/channels.ts: 8 of 10 (Rust 1060 of 1287 lines): ServiceChannels, PlatformChannels, EmbeddedBrowserWebviewChannels, CodingPlanWebviewChannels, PluginSandboxChannels, InternalChannels, HostMessageTypes, HostResponseTypes
5. apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts: 5 of 9 (Rust 350 of 1541 lines): buildSessionSnapshot, mapSessionSettings, mapSessionInfo, mapSessionProjection, resolveSessionContextUsage
6. apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts: 5 of 14 (Rust 3742 of 1273 lines): SESSION_TASK_TYPES, SESSION_TITLE_SOURCES, MESSAGE_VISIBILITIES, SYNTHETIC_USER_MESSAGE_SOURCES, MESSAGE_ANCHOR_ORIGINS
7. apps/zcode-cli/packages/cli/src/plugins-command-shared.ts: 4 of 12 (Rust 403 of 143 lines): BOOTSTRAP_EXPORTS, PluginsUsageError, resolveDep, reportPluginsError
8. apps/zcode-cli/packages/core/src/browser-client/facade.ts: 4 of 14 (Rust 2652 of 1166 lines): AlertDialog, BeforeUnloadDialog, ConfirmDialog, PromptDialog
9. apps/zcode-cli/packages/adapters/src/auth/bigmodel-oauth.ts: 3 of 3 (Rust 3 of 109 lines): BigmodelOAuthError, createBigmodelOAuthClient, createBigmodelOAuthState
10. apps/zcode-cli/packages/adapters/src/auth/cli-oauth.ts: 3 of 3 (Rust 3 of 266 lines): CliOAuthError, createCliOAuthClient, createCliOAuthPollToken
11. apps/zcode-cli/packages/adapters/src/mcp/official-auth.ts: 3 of 3 (Rust 3 of 563 lines): OfficialMcpAuthError, createOfficialMcpAuthFetch, mergeOfficialAuthHeaders
12. apps/zcode-cli/packages/contracts/src/tracing/tracer.ts: 3 of 8 (Rust 581 of 246 lines): getCurrentTraceContext, runWithContext, runWithContextAsync
13. apps/zcode-cli/packages/core/src/mcp/image-normalization.ts: 3 of 7 (Rust 143 of 406 lines): MCP_IMAGE_INLINE_BASE64_BYTES, MCP_IMAGE_INLINE_RAW_BYTES, normalizeMcpToolResultForModel
14. apps/zcode-cli/packages/core/src/repl/node-repl-runtime-helpers.ts: 3 of 5 (Rust 142 of 72 lines): createReplRequire, stringifyReplResult, normalizeReplError
15. packages/shared/src/highspeed.ts: 3 of 11 (Rust 458 of 232 lines): resolveHighspeedProviderId, isHighspeedProviderId, resolveHighspeedDrawProviderId
16. apps/zcode-cli/packages/adapters/src/auth/coding-plan-api-key.ts: 2 of 2 (Rust 3 of 233 lines): CodingPlanApiKeyError, createCodingPlanApiKeyResolver
17. apps/zcode-cli/packages/adapters/src/exec/bash-shell-provider.ts: 2 of 5 (Rust 456 of 341 lines): resolveWindowsBashShellProvider, resolveWindowsGitBashShell
18. apps/zcode-cli/packages/adapters/src/exec/execution-utils.ts: 2 of 16 (Rust 248 of 79 lines): abortSignalReason, waitForPromise
19. apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts: 2 of 2 (Rust 6 of 51 lines): getWindowsEnvValue, windowsExecutableCandidates
20. apps/zcode-cli/packages/adapters/src/fs/index.ts: 2 of 4 (Rust 2037 of 1878 lines): setRipgrepWorkerFactoryForTests, setRipgrepTimeoutMsForTests
21. apps/zcode-cli/packages/bootstrap/src/app/session-store.ts: 2 of 9 (Rust 411 of 153 lines): isClosableSessionStore, asInputHistoryStore
22. apps/zcode-cli/packages/cli/src/runtime-event-subscriber.ts: 2 of 2 (Rust 41 of 45 lines): readRuntimeFunction, readRuntimeEventSubscriber
23. apps/zcode-cli/packages/contracts/src/config/index.ts: 2 of 5 (Rust 803 of 410 lines): ConfigKey, ConfigScope
24. apps/zcode-cli/packages/contracts/src/hooks/workspace-hook-trust.ts: 2 of 15 (Rust 749 of 324 lines): WorkspaceHookTrustState, WORKSPACE_HOOK_STATE_ADMISSION_MAP
25. apps/zcode-cli/packages/contracts/src/interfaces/off-peak.port.ts: 2 of 2 (Rust 176 of 50 lines): isOffPeakQuotaFailure, isOffPeakEligibilityFailure
26. apps/zcode-cli/packages/contracts/src/model/invocation-context.ts: 2 of 2 (Rust 264 of 116 lines): getCurrentModelInvocationContext, runWithModelInvocationContext
27. apps/zcode-cli/packages/core/src/runtime/helpers/runtime-reminders.ts: 2 of 11 (Rust 558 of 299 lines): RUNTIME_MODE_REMINDER_CONFIG, TODO_REMINDER_CONFIG
28. apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts: 2 of 2 (Rust 6 of 67 lines): matchCmdDelete, matchRobocopyDelete
29. apps/zcode-cli/packages/tui/src/app-input-pane.tsx: 2 of 20 (Rust 549 of 258 lines): inputPaneContainerStyle, inputPaneTextareaStyle
30. apps/zcode-cli/packages/tui/src/app-input-status.tsx: 2 of 6 (Rust 358 of 298 lines): inputActiveStatusRow, inputComposerStatusRow
31. apps/zcode-cli/packages/tui/src/app-motion.tsx: 2 of 8 (Rust 328 of 211 lines): useShimmerFrame, useSpinnerFrame
32. apps/zcode-cli/packages/tui/src/app-session-event-handler.ts: 2 of 5 (Rust 543 of 123 lines): useSessionEventApplier, useSessionEventSubscription
33. packages/shared/src/test-ids.ts: 2 of 410 (Rust 457 of 866 lines): testId, virtualProjectActionTestId
34. packages/shared/src/zcode-protocol-v4/transport.ts: 2 of 76 (Rust 2907 of 1176 lines): V4_METHODS, V4_NOTIFICATIONS
35. apps/zcode-cli/packages/adapters/src/auth/shared-credentials.ts: 1 of 4 (Rust 740 of 383 lines): SHARED_ZCODE_CREDENTIAL_KEYS
36. apps/zcode-cli/packages/adapters/src/auth/zai-business-token-cache.ts: 1 of 1 (Rust 3 of 125 lines): ZaiBusinessTokenCache
37. apps/zcode-cli/packages/adapters/src/browser/executable.ts: 1 of 3 (Rust 741 of 93 lines): loadPlaywrightChromium
38. apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts: 1 of 1 (Rust 7 of 98 lines): createBashResourceTelemetry
39. apps/zcode-cli/packages/adapters/src/exec/execution-command.ts: 1 of 6 (Rust 525 of 286 lines): applyResolvedShellCommandForTest
40. apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-lifecycle.ts: 1 of 1 (Rust 616 of 389 lines): NodeExecutionAdapterLifecycle

## THIN: 12 files, by lines of the original

| original | lines | Rust code lines | values | moved |
|---|---|---|---|---|
| packages/shared/src/coding-plan-subscription.ts | 589 | 65 | 1 | 0 |
| apps/zcode-cli/packages/core/src/tool/executor/result-display.ts | 537 | 100 | 3 | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-text.ts | 362 | 64 | 11 | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-process.ts | 323 | 74 | 14 | 0 |
| apps/zcode-cli/packages/core/src/runtime/off-peak/runtime.ts | 283 | 109 | 9 | 0 |
| packages/shared/src/node/atomicFileLock.ts | 275 | 62 | 1 | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-git.ts | 243 | 63 | 12 | 0 |
| apps/zcode-cli/packages/core/src/runtime/off-peak/lifecycle.ts | 242 | 56 | 1 | 0 |
| apps/zcode-cli/packages/adapters/src/mcp/windows-job-object.ts | 200 | 97 | 1 | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-file.ts | 195 | 37 | 6 | 0 |
| apps/zcode-cli/packages/contracts/src/tools/json-schema.ts | 133 | 43 | 3 | 0 |
| packages/shared/src/uuid.ts | 58 | 19 | 2 | 0 |

## Rows whose Rust file has 2 to 10 lines: 28 (they count as ported)

| original | lines | Rust lines | classes | banned path |
|---|---|---|---|---|
| apps/zcode-cli/packages/adapters/src/mcp/official-auth.ts | 563 | 3 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/adapters/src/auth/cli-oauth.ts | 266 | 3 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/adapters/src/auth/coding-plan-api-key.ts | 233 | 3 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/adapters/src/auth/zai-business-token-cache.ts | 125 | 3 | GAPS+HEADER-OPEN | 1 |
| apps/zcode-cli/packages/core/src/tool/handlers/guarded/cmd.ts | 117 | 6 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/adapters/src/auth/bigmodel-oauth.ts | 109 | 3 | GAPS+HEADER-OPEN | 1 |
| apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts | 98 | 7 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts | 67 | 6 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts | 51 | 6 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification-telemetry.ts | 37 | 5 | GAPS+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/permission-options.ts | 8 | 8 | TYPES-ONLY | 0 |
| packages/shared/src/mcp-apps/index.ts | 8 | 10 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/adapters/src/auth/index.ts | 7 | 8 | TYPES-ONLY+HEADER-OPEN | 0 |
| apps/zcode-cli/packages/core/src/permission/index.ts | 6 | 5 | TYPES-ONLY | 0 |
| packages/shared/src/browser-use/index.ts | 6 | 8 | TYPES-ONLY | 0 |
| packages/shared/src/source-server/index.ts | 6 | 9 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy.ts | 5 | 7 | TYPES-ONLY | 0 |
| packages/provider/src/config/index.ts | 5 | 8 | TYPES-ONLY | 0 |
| packages/shared/src/web-remote-relay/index.ts | 5 | 10 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/cli/src/command-center/slash-command-help.ts | 4 | 7 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-domain.ts | 4 | 7 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags.ts | 4 | 7 | TYPES-ONLY | 0 |
| packages/zcode-cua/host-display-contract.js | 3 | 8 | BY-NAMES-WHOLE | 0 |
| apps/zcode-cli/packages/core/src/runtime-task/index.ts | 2 | 5 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/core/src/tool/executor.ts | 2 | 5 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/contracts/src/path/index.ts | 1 | 6 | TYPES-ONLY | 0 |
| apps/zcode-cli/packages/core/src/subagent/runtime-task-registry.ts | 1 | 4 | TYPES-ONLY | 0 |
| packages/shared/src/gen-ui/index.ts | 1 | 3 | TYPES-ONLY | 0 |

## HEADER-OPEN, by crate

The words say that the header holds them, not that something is open: `missing` and `later` also describe behaviour.

| word | files |
|---|---|
| OPEN | 2 |
| NOT WHOLE | 2 |
| NOT HERE | 3 |
| not ported | 111 |
| in part | 3 |
| stand-in | 2 |
| not yet | 7 |
| skeleton | 7 |
| not this run | 0 |
| partial | 27 |
| missing | 36 |
| later | 28 |

### zc-adapters (50)

- crates/zc-adapters/src/auth/bigmodel_oauth.rs: not ported,not yet
- crates/zc-adapters/src/auth/cli_oauth.rs: not ported,not yet
- crates/zc-adapters/src/auth/coding_plan_api_key.rs: not ported,not yet
- crates/zc-adapters/src/auth/index.rs: not ported
- crates/zc-adapters/src/auth/shared_credentials.rs: not ported
- crates/zc-adapters/src/auth/zai_business_token_cache.rs: not ported,not yet
- crates/zc-adapters/src/browser/executable.rs: NOT WHOLE,missing
- crates/zc-adapters/src/browser/index.rs: not ported,missing
- crates/zc-adapters/src/browser/playwright_command.rs: partial
- crates/zc-adapters/src/config/env_config_adapter.rs: later
- crates/zc-adapters/src/config/file_config_adapter.rs: not ported,missing
- crates/zc-adapters/src/config/schema.rs: not ported
- crates/zc-adapters/src/context/git_snapshot.rs: partial
- crates/zc-adapters/src/device/cli_device_mid.rs: later
- crates/zc-adapters/src/exec/bash_file_output.rs: not ported
- crates/zc-adapters/src/exec/bash_resource_telemetry.rs: not ported
- crates/zc-adapters/src/exec/bash_shell_provider.rs: not ported
- crates/zc-adapters/src/exec/execution_adapter_types.rs: not ported
- crates/zc-adapters/src/exec/execution_command.rs: not ported
- crates/zc-adapters/src/exec/node_execution_adapter_process.rs: not ported,later
- crates/zc-adapters/src/exec/node_execution_adapter_run.rs: not ported,later
- crates/zc-adapters/src/exec/output_encoding.rs: not ported
- crates/zc-adapters/src/exec/windows_executable.rs: not ported
- crates/zc-adapters/src/fs/index.rs: missing
- crates/zc-adapters/src/http/public_egress_policy.rs: not ported
- crates/zc-adapters/src/mcp/index.rs: not ported
- crates/zc-adapters/src/mcp/oauth_credentials.rs: not ported
- crates/zc-adapters/src/mcp/oauth_refresh.rs: missing
- crates/zc-adapters/src/mcp/official_auth.rs: not ported,not yet
- crates/zc-adapters/src/mcp/process_tree.rs: not ported
- crates/zc-adapters/src/mcp/stdio_transport.rs: not ported
- crates/zc-adapters/src/model/endpoint_routing_edition/index.rs: not ported
- crates/zc-adapters/src/model/model_execution.rs: not ported
- crates/zc-adapters/src/model/runner_debug.rs: not ported
- crates/zc-adapters/src/model/runner_generate.rs: not ported
- crates/zc-adapters/src/model/runner_options.rs: not ported
- crates/zc-adapters/src/model/runner_runtime_headers.rs: not ported
- crates/zc-adapters/src/model/runner_runtime.rs: not ported
- crates/zc-adapters/src/model/runner_stream.rs: not ported
- crates/zc-adapters/src/model/runner.rs: not ported
- crates/zc-adapters/src/model/stream_retry_boundary.rs: partial
- crates/zc-adapters/src/model/tool_transform.rs: later
- crates/zc-adapters/src/network/incoming_response.rs: missing
- crates/zc-adapters/src/plugins/mcp.rs: missing
- crates/zc-adapters/src/plugins/plugin_components.rs: missing
- crates/zc-adapters/src/plugins/types.rs: partial
- crates/zc-adapters/src/skills/scan.rs: missing
- crates/zc-adapters/src/storage/session_store/rows.rs: OPEN,missing
- crates/zc-adapters/src/storage/workspace_hook_trust_store.rs: not ported
- crates/zc-adapters/src/workflow/index.rs: later

### zc-bootstrap (12)

- crates/zc-bootstrap/src/app/bundled_skills.rs: missing
- crates/zc-bootstrap/src/app/cli_default_selection.rs: missing
- crates/zc-bootstrap/src/app/create_app.rs: not ported,later
- crates/zc-bootstrap/src/app/legacy_cli_personal_provider_config_importer.rs: missing
- crates/zc-bootstrap/src/app/model_catalog_port.rs: missing
- crates/zc-bootstrap/src/app/node_repl_browser_broker.rs: missing
- crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs: not ported
- crates/zc-bootstrap/src/app/provider_registry_model_runtime.rs: not ported
- crates/zc-bootstrap/src/app/runtime_config.rs: partial
- crates/zc-bootstrap/src/app/session_facade.rs: missing
- crates/zc-bootstrap/src/app/session_store.rs: not ported
- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs: not ported,partial

### zc-cli (8)

- crates/zc-cli/src/bootstrap_loader.rs: stand-in
- crates/zc-cli/src/cli_types.rs: not ported,partial
- crates/zc-cli/src/env.rs: not ported
- crates/zc-cli/src/headless_browser.rs: not ported,stand-in
- crates/zc-cli/src/main_.rs: partial
- crates/zc-cli/src/prompt_command.rs: missing
- crates/zc-cli/src/provider_runtime_env.rs: not ported,missing
- crates/zc-cli/src/run.rs: partial

### zc-contracts (7)

- crates/zc-contracts/src/config/index.rs: partial
- crates/zc-contracts/src/hooks/index.rs: partial
- crates/zc-contracts/src/hooks/workspace_hook_trust_store.rs: partial
- crates/zc-contracts/src/interfaces/mcp_port.rs: not ported
- crates/zc-contracts/src/plugins/index.rs: partial
- crates/zc-contracts/src/tools/get_workflow_run_roster.rs: missing
- crates/zc-contracts/src/tracing/tracer.rs: not ported

### zc-core (91)

- crates/zc-core/src/agent/read_file_state_hydrator.rs: not ported
- crates/zc-core/src/agent/tool_part_order.rs: later
- crates/zc-core/src/browser_client/documentation.rs: missing
- crates/zc-core/src/browser_client/manifest.rs: NOT WHOLE,not ported,missing
- crates/zc-core/src/context/builder.rs: later
- crates/zc-core/src/hooks/configured_runner_input.rs: missing
- crates/zc-core/src/index.rs: skeleton
- crates/zc-core/src/mcp/image_normalization.rs: not ported
- crates/zc-core/src/mcp/index.rs: not ported,later
- crates/zc-core/src/memory/recall/index.rs: skeleton
- crates/zc-core/src/plugin_reference/catalog.rs: later
- crates/zc-core/src/repl/executors.rs: OPEN
- crates/zc-core/src/repl/node_repl_session.rs: NOT HERE
- crates/zc-core/src/runtime_task/notification.rs: not ported,skeleton
- crates/zc-core/src/runtime/agent_runtime.rs: not ported,skeleton,partial
- crates/zc-core/src/runtime/deps.rs: not ported
- crates/zc-core/src/runtime/helpers/compact_preservation.rs: not ported
- crates/zc-core/src/runtime/helpers/compact_selection.rs: not ported
- crates/zc-core/src/runtime/helpers/compact.rs: not ported
- crates/zc-core/src/runtime/helpers/index.rs: skeleton
- crates/zc-core/src/runtime/helpers/model_anomaly.rs: partial
- crates/zc-core/src/runtime/helpers/plan_file_continuity.rs: later
- crates/zc-core/src/runtime/helpers/project_memory_agent.rs: not ported
- crates/zc-core/src/runtime/helpers/project_memory_dream.rs: not ported
- crates/zc-core/src/runtime/helpers/project_memory_extraction.rs: not ported
- crates/zc-core/src/runtime/helpers/project_memory_recall.rs: not ported
- crates/zc-core/src/runtime/helpers/rewind.rs: not ported
- crates/zc-core/src/runtime/helpers/runtime_reminders.rs: not ported
- crates/zc-core/src/runtime/helpers/runtime_tools.rs: not ported
- crates/zc-core/src/runtime/helpers/steering.rs: missing
- crates/zc-core/src/runtime/internal.rs: not ported
- crates/zc-core/src/runtime/methods/compact_active_helpers.rs: not ported
- crates/zc-core/src/runtime/methods/compact_active.rs: not ported
- crates/zc-core/src/runtime/methods/compact_summary_model_request.rs: not ported
- crates/zc-core/src/runtime/methods/config.rs: not ported
- crates/zc-core/src/runtime/methods/context.rs: missing
- crates/zc-core/src/runtime/methods/events.rs: not ported,skeleton
- crates/zc-core/src/runtime/methods/goal_summary_title.rs: not ported
- crates/zc-core/src/runtime/methods/model.rs: not ported
- crates/zc-core/src/runtime/methods/reasoning_stream.rs: later
- crates/zc-core/src/runtime/methods/session_title.rs: not ported
- crates/zc-core/src/runtime/methods/streaming_recovery.rs: partial
- crates/zc-core/src/runtime/methods/subagent_messages.rs: not ported
- crates/zc-core/src/runtime/methods/subagent.rs: not ported,in part
- crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs: not ported
- crates/zc-core/src/runtime/methods/target_completion_verification.rs: not ported
- crates/zc-core/src/runtime/methods/title_generation_sidecar.rs: not ported
- crates/zc-core/src/runtime/methods/turn_loop.rs: not ported
- crates/zc-core/src/runtime/methods/turn_model_step.rs: not ported,later
- crates/zc-core/src/runtime/methods/turn_output_token_continuation.rs: not ported
- crates/zc-core/src/runtime/methods/turn.rs: not ported
- crates/zc-core/src/runtime/methods/workspace_fork.rs: not ported
- crates/zc-core/src/runtime/methods/workspace_generate_text.rs: not ported
- crates/zc-core/src/runtime/off_peak/lifecycle.rs: not ported
- crates/zc-core/src/runtime/off_peak/model_binding.rs: not ported
- crates/zc-core/src/runtime/off_peak/runtime.rs: not ported
- crates/zc-core/src/runtime/permission_full_access.rs: later
- crates/zc-core/src/runtime/permission_grant_recovery.rs: not yet
- crates/zc-core/src/session_context/parts.rs: in part
- crates/zc-core/src/session_context/read_session_context.rs: not ported
- crates/zc-core/src/subagent/coordinator_response.rs: not ported
- crates/zc-core/src/subagent/listing.rs: not ported,later
- crates/zc-core/src/subagent/profile.rs: not ported,missing,later
- crates/zc-core/src/subagent/runner.rs: not ported,in part
- crates/zc-core/src/tool/executor/background_task_registry.rs: not ported
- crates/zc-core/src/tool/executor/background_tasks.rs: not ported
- crates/zc-core/src/tool/executor/permission_capability.rs: not ported
- crates/zc-core/src/tool/executor/permission_input.rs: not ported
- crates/zc-core/src/tool/executor/permission_response.rs: not ported
- crates/zc-core/src/tool/executor/result_content_projection.rs: not ported
- crates/zc-core/src/tool/executor/result_display.rs: not ported
- crates/zc-core/src/tool/executor/result_serialization.rs: not ported
- crates/zc-core/src/tool/executor/telemetry.rs: not ported,missing
- crates/zc-core/src/tool/executor/workflow_observation_display.rs: skeleton
- crates/zc-core/src/tool/handlers/bash_readonly_policy_types.rs: later
- crates/zc-core/src/tool/handlers/bash.rs: not ported,not yet
- crates/zc-core/src/tool/handlers/create_workflow_source.rs: not ported,later
- crates/zc-core/src/tool/handlers/escalate.rs: missing
- crates/zc-core/src/tool/handlers/guarded/cmd.rs: not ported
- crates/zc-core/src/tool/handlers/guarded/command.rs: not ported
- crates/zc-core/src/tool/handlers/guarded/windows_delete.rs: not ported
- crates/zc-core/src/tool/handlers/node_repl.rs: missing
- crates/zc-core/src/tool/handlers/read_session_context.rs: not ported
- crates/zc-core/src/tool/handlers/read_text.rs: partial
- crates/zc-core/src/tool/handlers/read.rs: not ported
- crates/zc-core/src/tool/handlers/task_output.rs: not ported
- crates/zc-core/src/tool/handlers/webfetch_content.rs: not ported
- crates/zc-core/src/tool/json_schema.rs: missing
- crates/zc-core/src/workflow/definition.rs: later
- crates/zc-core/src/workflow/expert/runtime_context.rs: partial
- crates/zc-core/src/workflow/scheduler/graph.rs: partial

### zc-i18n (1)

- crates/zc-i18n/src/locale.rs: missing

### zc-provider-node (1)

- crates/zc-provider-node/src/provider_config_file_codec.rs: missing

### zc-services (1)

- crates/zc-services/src/data_root/types.rs: missing

### zc-shared (19)

- crates/zc-shared/src/background_task_notifications.rs: later
- crates/zc-shared/src/data_root.rs: missing
- crates/zc-shared/src/highspeed.rs: not ported
- crates/zc-shared/src/onboarding_record.rs: later
- crates/zc-shared/src/protocol.rs: partial
- crates/zc-shared/src/remote_app_config.rs: partial
- crates/zc-shared/src/rewards_bridge.rs: not ported
- crates/zc-shared/src/sqlite_migrations/backup.rs: not ported
- crates/zc-shared/src/streaming_tool_input_preview.rs: partial
- crates/zc-shared/src/subagents_types.rs: partial
- crates/zc-shared/src/update.rs: partial
- crates/zc-shared/src/web_remote_control.rs: later
- crates/zc-shared/src/workspace_hook_config.rs: partial
- crates/zc-shared/src/zcode_protocol_v4/attachment_faults.rs: missing
- crates/zc-shared/src/zcode_protocol_v4/coalesce.rs: later
- crates/zc-shared/src/zcode_protocol_v4/delta.rs: partial
- crates/zc-shared/src/zcode_protocol_v4/profiles.rs: missing
- crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs: later
- crates/zc-shared/src/zcode_tool_projection_memory.rs: missing

### zc-tui (6)

- crates/zc-tui/src/app_input_pane.rs: later
- crates/zc-tui/src/app_shiki_diff_view.rs: NOT HERE
- crates/zc-tui/src/app_shiki_highlighter.rs: NOT HERE
- crates/zc-tui/src/app.rs: later
- crates/zc-tui/src/index.rs: partial
- crates/zc-tui/src/theme/legacy_palette.rs: later
