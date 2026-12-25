# The names that stand nowhere, settled one by one

Judged: 189 of 189 names. 155 verdicts rest on a read, 14 on a search line alone, 20 on the note of run 7.
Run 10 read the 26 RENAMED and FOLDED rows of run 8 that rested on a search line (one read of the named place each): all 26 verdicts stood, none was corrected. The rows that still rest on a search line are HEADER SAYS SO and BANNED, which may.

Written by lanes/t24/tools/gaps.c from PORT-AUDIT.tsv, tools/gap-verdicts.tsv (runs 8 and 9) and tools/audit-verdicts.tsv (the 20 of run 7, whose banned ones are shown as BANNED); tree read at commit 12d1c39 with two porting lanes at work. A verdict is a reading of at most two places, not a test run. A Rust module path is written with slashes, also inside a quoted header line.

## What the verdicts rest on

| verdict | read | search line | run 7 |
|---|---|---|---|
| NOT PORTED | 3 | 0 | 3 |
| RENAMED | 78 | 0 | 6 |
| FOLDED | 32 | 0 | 5 |
| NOT NEEDED | 6 | 0 | 3 |
| BANNED | 13 | 1 | 3 |
| HEADER SAYS SO | 23 | 13 | 0 |
| UNSETTLED | 0 | 0 | 0 |
| NOT JUDGED | 0 | 0 | 0 |

## Sums (names: 189)

| crate | NOT PORTED | RENAMED | FOLDED | NOT NEEDED | BANNED | HEADER SAYS SO | UNSETTLED | NOT JUDGED | all |
|---|---|---|---|---|---|---|---|---|---|
| zc-adapters | 2 | 1 | 9 | 4 | 13 | 6 | 0 | 0 | 35 |
| zc-bootstrap | 1 | 0 | 1 | 0 | 1 | 8 | 0 | 0 | 11 |
| zc-cli | 0 | 5 | 2 | 3 | 0 | 1 | 0 | 0 | 11 |
| zc-contracts | 0 | 36 | 6 | 0 | 2 | 0 | 0 | 0 | 44 |
| zc-core | 1 | 9 | 10 | 0 | 0 | 19 | 0 | 0 | 39 |
| zc-services | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 1 |
| zc-shared | 2 | 12 | 1 | 0 | 1 | 2 | 0 | 0 | 18 |
| zc-tui | 0 | 21 | 8 | 1 | 0 | 0 | 0 | 0 | 30 |
| ALL | 6 | 84 | 37 | 9 | 17 | 36 | 0 | 0 | 189 |

Names that the rule of audit.c finds in the tree of today (added or renamed since run 7): 2.

## NOT PORTED (6), by the number of ledger files that import the name

| importers | name | original | Rust file | lane | rests on | evidence | what it is |
|---|---|---|---|---|---|---|---|
| 1 | loadPlaywrightChromium | apps/zcode-cli/packages/adapters/src/browser/executable.ts | crates/zc-adapters/src/browser/executable.rs | t18 | run 7 (its note) | run 7 | the header says NOT WHOLE and names it |
| 1 | createMcpAdapterConnectionPool | apps/zcode-cli/packages/adapters/src/mcp/index.ts | crates/zc-adapters/src/mcp/index.rs | t23 | read | crates/zc-adapters/src/mcp/pool.rs:374 | builds a connection pool whose members are MCP adapters; only the generic pool stands, and the one call of it found under crates/ is in the pool's test |
| 1 | resolveOfficialPluginNameByHostMcpServerName | apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts | crates/zc-bootstrap/src/app/official_plugin_definitions.rs | t23 | run 7 (its note) | run 7 | a lookup of the original used by zcode-protocol/process-child-processes.ts; no such lookup found under crates/ |
| 1 | buildSessionContextMaterial | apps/zcode-cli/packages/core/src/session-context/read-session-context.ts | crates/zc-core/src/session_context/read_session_context.rs | t23 | run 7 (its note) | run 7 | the header says Not ported yet |
| 0 | testId | packages/shared/src/test-ids.ts | crates/zc-shared/src/test_ids.rs | t23 | read | crates/zc-shared/src/test_ids.rs:1 | joins a base id and a suffix with a hyphen; the Rust file holds the constants and no function |
| 0 | virtualProjectActionTestId | packages/shared/src/test-ids.ts | crates/zc-shared/src/test_ids.rs | t23 | read | crates/zc-shared/src/test_ids.rs:1 | builds the test id of a virtual project action, with a context mark for file actions and task creation; the Rust file holds no function |

## Left out, and the file's header says so (36), by the number of ledger files that import the name

| importers | name | original | Rust file | lane | rests on | evidence | the header's line |
|---|---|---|---|---|---|---|---|
| 5 | NodeReplSession | apps/zcode-cli/packages/core/src/repl/node-repl-session.ts | crates/zc-core/src/repl/node_repl_session.rs | t18 | search line | crates/zc-core/src/repl/node_repl_session.rs:4 | NOT HERE YET: `NodeReplWriteSink` (it holds a function), `NodeReplSessionOptions`, `NodeReplSession`.  |
| 2 | windowsExecutableCandidates | apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts | crates/zc-adapters/src/exec/windows_executable.rs | no lane | read | crates/zc-adapters/src/exec/windows_executable.rs:4 | NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix only), and its only callers are the Windows branches of `execution_command` and |
| 2 | createZCodeApp | apps/zcode-cli/packages/bootstrap/src/app/create-app.ts | crates/zc-bootstrap/src/app/create_app.rs | t23 | search line | crates/zc-bootstrap/src/app/create_app.rs:35 | Not ported yet (original line ranges of `createZCodeApp`): 359 to 559 (ports, the model adapter), 571 to 739 (the workflow bridges), 794 to 1289 (startup completion and the app |
| 2 | isClosableSessionStore | apps/zcode-cli/packages/bootstrap/src/app/session-store.ts | crates/zc-bootstrap/src/app/session_store.rs | t23 | read | crates/zc-bootstrap/src/app/session_store.rs:7 | for the two methods on the object. A store with one of the two cannot exist here. - `isClosableSessionStore` is the same kind of test and is NOT PORTED: the close of the session |
| 2 | buildSessionSnapshot | apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs | t23 | search line | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4 | stream-json output uses. Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, |
| 2 | mapSessionInfo | apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs | t23 | search line | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:5 | `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, todo groups), which needs message_mapper.rs, model_mapper.rs and slash_commands.rs. |
| 2 | mapSessionSettings | apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs | t23 | search line | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:5 | `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, todo groups), which needs message_mapper.rs, model_mapper.rs and slash_commands.rs. |
| 2 | resolveSessionContextUsage | apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs | t23 | search line | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:5 | `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, todo groups), which needs message_mapper.rs, model_mapper.rs and slash_commands.rs. |
| 2 | createCliProviderRefreshReporter | apps/zcode-cli/packages/cli/src/provider-runtime-env.ts | crates/zc-cli/src/provider_runtime_env.rs | t23 | read | crates/zc-cli/src/provider_runtime_env.rs:12 | - `createCliProviderRefreshReporter` prints the built-in refresh events; no remote refresh exists in this build (the original's de-Zhipu CLI also stopped the CDN source), so it is |
| 2 | createBrowserApiProxy | apps/zcode-cli/packages/core/src/browser-client/manifest.ts | crates/zc-core/src/browser_client/manifest.rs | t18 | search line | crates/zc-core/src/browser_client/manifest.rs:7 | NOT WHOLE: `createBrowserApiProxy` is a JavaScript `Proxy` around the objects that the model's code holds. It belongs to the `js` child (`repl/node_repl_session.rs`), which is not ported. |
| 2 | normalizeMcpToolResultForModel | apps/zcode-cli/packages/core/src/mcp/image-normalization.ts | crates/zc-core/src/mcp/image_normalization.rs | no lane | read | crates/zc-core/src/mcp/image_normalization.rs:7 | nothing is stored or resized): `normalizeMcpToolResultForModel` (the artifact copy of oversized images, the node_repl compression, the official CUA frame checks), the size |
| 1 | createBashResourceTelemetry | apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts | crates/zc-adapters/src/exec/bash_resource_telemetry.rs | no lane | read | crates/zc-adapters/src/exec/bash_resource_telemetry.rs:5 | NOT PORTED, by design: the port has no telemetry (docs/PORTING.md section 7), and the adapter option that would receive the samples (`onToolExecResource`) is not part of |
| 1 | createPublicEgressLookup | apps/zcode-cli/packages/adapters/src/http/public-egress-policy.ts | crates/zc-adapters/src/http/public_egress_policy.rs | no lane | search line | crates/zc-adapters/src/http/public_egress_policy.rs:7 | (`std/net/ToSocketAddrs`). `createPublicEgressLookup` (the same check installed as the socket's `lookup` hook, so that the connection uses the checked addresses) is not ported: |
| 1 | asInputHistoryStore | apps/zcode-cli/packages/bootstrap/src/app/session-store.ts | crates/zc-bootstrap/src/app/session_store.rs | t23 | search line | crates/zc-bootstrap/src/app/session_store.rs:7 | for the two methods on the object. A store with one of the two cannot exist here. - `isClosableSessionStore` is the same kind of test and is NOT PORTED: the close of the session |
| 1 | MCP_IMAGE_INLINE_BASE64_BYTES | apps/zcode-cli/packages/core/src/mcp/image-normalization.ts | crates/zc-core/src/mcp/image_normalization.rs | no lane | read | crates/zc-core/src/mcp/image_normalization.rs:9 | constants `MCP_IMAGE_INLINE_BASE64_BYTES`, `MCP_IMAGE_INLINE_RAW_BYTES`, `HOST_NODE_REPL_IMAGE_MAX_DIMENSION` and the file name helpers. |
| 1 | MCP_IMAGE_INLINE_RAW_BYTES | apps/zcode-cli/packages/core/src/mcp/image-normalization.ts | crates/zc-core/src/mcp/image_normalization.rs | no lane | read | crates/zc-core/src/mcp/image_normalization.rs:9 | constants `MCP_IMAGE_INLINE_BASE64_BYTES`, `MCP_IMAGE_INLINE_RAW_BYTES`, `HOST_NODE_REPL_IMAGE_MAX_DIMENSION` and the file name helpers. |
| 1 | runTargetCompletionVerificationWithTelemetry | apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification-telemetry.ts | crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs | no lane | read | crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs:2 | (37 lines): `runTargetCompletionVerificationWithTelemetry` wraps the verification in an agent telemetry scope. Not ported (PORTING.md section 7, no telemetry): the caller, |
| 1 | OfficialCuaFrameContractError | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:8 | projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, |
| 1 | appendHookToPersistedArtifactPreview | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:9 | hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, `appendHookWithoutReorderingStructuredContent`, `projectHookAugmentedModelContent`, |
| 1 | appendHookWithoutReorderingStructuredContent | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:10 | `appendHookWithoutReorderingStructuredContent`, `projectHookAugmentedModelContent`, `isPersistedArtifactPreview`). |
| 1 | isPersistedArtifactPreview | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:11 | `isPersistedArtifactPreview`).  |
| 1 | projectOfficialCuaStructuredContent | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:8 | projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, |
| 1 | projectToolReferenceContent | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:7 | `projectToolReferenceContent` (ToolSearch's `tool_reference` blocks), the official CUA frame projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the |
| 1 | analyzeCmdCommand | apps/zcode-cli/packages/core/src/tool/handlers/guarded/cmd.ts | crates/zc-core/src/tool/handlers/guarded/cmd.rs | no lane | read | crates/zc-core/src/tool/handlers/guarded/cmd.rs:4 | NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix only); `guarded/command/match_dangerous_command` answers `Unsupported` for the CMD |
| 1 | matchCmdDelete | apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts | crates/zc-core/src/tool/handlers/guarded/windows_delete.rs | no lane | read | crates/zc-core/src/tool/handlers/guarded/windows_delete.rs:4 | NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix only); `guarded/command/match_dangerous_command` answers `Unsupported` for the CMD dialect |
| 1 | matchRobocopyDelete | apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts | crates/zc-core/src/tool/handlers/guarded/windows_delete.rs | no lane | search line | crates/zc-core/src/tool/handlers/guarded/command.rs:172 | matchRobocopyDelete (Windows) is not ported. return RuleMatch/Unsupported; |
| 1 | maybePersistRawContent | apps/zcode-cli/packages/core/src/tool/handlers/webfetch-content.ts | crates/zc-core/src/tool/handlers/webfetch_content.rs | no lane | search line | crates/zc-core/src/tool/handlers/webfetch_content.rs:6 | `maybePersistRawContent` is not ported: the tool context has no artifact store port yet, so a large page is never stored and `artifactUri` / `artifactPath` stay absent. |
| 1 | resolveHighspeedDrawProviderId | packages/shared/src/highspeed.ts | crates/zc-shared/src/highspeed.rs | no lane | search line | crates/zc-shared/src/highspeed.rs:7 | `resolveHighspeedDrawProviderId`) and the private lookup map behind them are not ported.  |
| 0 | resolveWindowsBashShellProvider | apps/zcode-cli/packages/adapters/src/exec/bash-shell-provider.ts | crates/zc-adapters/src/exec/bash_shell_provider.rs | t23 | read | crates/zc-adapters/src/exec/bash_shell_provider.rs:10 | (`resolveWindowsGitBashShell`, `resolveWindowsBashShellProvider`, `inferWindowsGitBashPathsFromGitExe`, `resolveWindowsCmdOverridePath`). On `win32` without a |
| 0 | resolveWindowsGitBashShell | apps/zcode-cli/packages/adapters/src/exec/bash-shell-provider.ts | crates/zc-adapters/src/exec/bash_shell_provider.rs | t23 | read | crates/zc-adapters/src/exec/bash_shell_provider.rs:10 | (`resolveWindowsGitBashShell`, `resolveWindowsBashShellProvider`, `inferWindowsGitBashPathsFromGitExe`, `resolveWindowsCmdOverridePath`). On `win32` without a |
| 0 | getWindowsEnvValue | apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts | crates/zc-adapters/src/exec/windows_executable.rs | no lane | read | crates/zc-adapters/src/exec/windows_executable.rs:4 | NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix only), and its only callers are the Windows branches of `execution_command` and |
| 0 | mapSessionProjection | apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-mapper.ts | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs | t23 | read | crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:5 | `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, todo groups), which needs message_mapper.rs, model_mapper.rs and slash_commands.rs. |
| 0 | OFFICIAL_CUA_FRAME_CONTRACT_ERROR_CODE | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:8 | projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, |
| 0 | OFFICIAL_CUA_TEXT_TRUNCATION_MARKER | apps/zcode-cli/packages/core/src/tool/executor/result-content-projection.ts | crates/zc-core/src/tool/executor/result_content_projection.rs | t23 | read | crates/zc-core/src/tool/executor/result_content_projection.rs:8 | projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, |
| 0 | OFFICIAL_CUA_INVALID_RASTER_RECOVERY_TEXT | apps/zcode-cli/packages/core/src/tool/executor/result-serialization.ts | crates/zc-core/src/tool/executor/result_serialization.rs | no lane | read | crates/zc-core/src/tool/executor/result_serialization.rs:13 | official CUA frame protection (no ported tool produces either), `appendHookAdditionalContexts` (no hooks run in the port). |
| 0 | installRewardsPageBridge | packages/shared/src/rewardsBridge.ts | crates/zc-shared/src/rewards_bridge.rs | no lane | search line | crates/zc-shared/src/rewards_bridge.rs:4 | `installRewardsPageBridge` is not ported: it is a JavaScript function that the preload serializes into the web page's main world (it installs `window.zcodeBridge`); it has no Rust |

## UNSETTLED (0), by the number of ledger files that import the name


## NOT PORTED and HEADER SAYS SO by owning lane

| lane | NOT PORTED | HEADER SAYS SO |
|---|---|---|
| t26 | 0 | 0 |
| t23 | 5 | 19 |
| t18 | 1 | 2 |
| no lane | 0 | 15 |
