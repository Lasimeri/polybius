# THE REGISTER: what the port's own file headers say is open

Written by lanes/t25/register.c (rules: heads of sentences.h, kinds.h, md.h); state of crates/ at HEAD 5b4a42a plus the working tree.
Table with every sentence: lanes/t25/OPEN-REGISTER.tsv. Kinds are assigned BY RULE; the check of 30 rows
(open-check.tsv) found the sentence cut right in 30 and the kind right in 28, before the rule was repaired.
A module path with two colons is written with a slash in its place. A character above U+007E is written \u{X}.
A header sentence is what a lane wrote at some time: it can be out of date.

## Sums by crate and kind: sentences

| crate | WAITS_ON_FILE | WAITS_ON_OWNER | NOT_PORTED | READ_NOT_PROBED | DEVIATION | OTHER_SYSTEM | OTHER | all |
|---|---|---|---|---|---|---|---|---|
| zc-adapters | 2 | 8 | 32 | 2 | 260 | 11 | 84 | 399 |
| zc-bootstrap | 1 | 4 | 7 | 10 | 102 | 1 | 35 | 160 |
| zc-cli | 1 | 5 | 3 | 0 | 35 | 0 | 14 | 58 |
| zc-contracts | 1 | 0 | 5 | 0 | 206 | 0 | 53 | 265 |
| zc-core | 38 | 13 | 61 | 1 | 470 | 5 | 187 | 775 |
| zc-cua | 0 | 0 | 1 | 0 | 2 | 0 | 0 | 3 |
| zc-dwf | 0 | 0 | 2 | 0 | 4 | 0 | 1 | 7 |
| zc-i18n | 0 | 0 | 0 | 0 | 10 | 0 | 3 | 13 |
| zc-node-repl-host | 0 | 0 | 0 | 0 | 3 | 0 | 1 | 4 |
| zc-option-map | 0 | 0 | 0 | 0 | 14 | 0 | 3 | 17 |
| zc-provider | 0 | 0 | 0 | 0 | 45 | 0 | 10 | 55 |
| zc-provider-node | 0 | 0 | 0 | 0 | 28 | 1 | 7 | 36 |
| zc-services | 0 | 5 | 0 | 0 | 11 | 1 | 7 | 24 |
| zc-shared | 0 | 2 | 6 | 0 | 266 | 3 | 82 | 359 |
| zc-shared-types | 0 | 0 | 0 | 0 | 3 | 0 | 1 | 4 |
| zc-tui | 0 | 2 | 3 | 0 | 53 | 1 | 9 | 68 |
| ALL | 43 | 39 | 120 | 13 | 1512 | 23 | 497 | 2247 |

## Sums by crate and kind: files (a file stands under each kind it has; `all` counts it once)

| crate | WAITS_ON_FILE | WAITS_ON_OWNER | NOT_PORTED | READ_NOT_PROBED | DEVIATION | OTHER_SYSTEM | OTHER | all |
|---|---|---|---|---|---|---|---|---|
| zc-adapters | 2 | 8 | 29 | 2 | 105 | 11 | 78 | 126 |
| zc-bootstrap | 1 | 4 | 5 | 10 | 47 | 1 | 31 | 50 |
| zc-cli | 1 | 5 | 3 | 0 | 16 | 0 | 12 | 19 |
| zc-contracts | 1 | 0 | 5 | 0 | 87 | 0 | 51 | 90 |
| zc-core | 28 | 12 | 57 | 1 | 203 | 5 | 164 | 289 |
| zc-cua | 0 | 0 | 1 | 0 | 2 | 0 | 0 | 3 |
| zc-dwf | 0 | 0 | 2 | 0 | 1 | 0 | 1 | 3 |
| zc-i18n | 0 | 0 | 0 | 0 | 3 | 0 | 3 | 3 |
| zc-node-repl-host | 0 | 0 | 0 | 0 | 3 | 0 | 1 | 4 |
| zc-option-map | 0 | 0 | 0 | 0 | 5 | 0 | 3 | 5 |
| zc-provider | 0 | 0 | 0 | 0 | 18 | 0 | 10 | 18 |
| zc-provider-node | 0 | 0 | 0 | 0 | 15 | 1 | 7 | 15 |
| zc-services | 0 | 3 | 0 | 0 | 6 | 1 | 6 | 8 |
| zc-shared | 0 | 2 | 6 | 0 | 115 | 3 | 79 | 129 |
| zc-shared-types | 0 | 0 | 0 | 0 | 1 | 0 | 1 | 1 |
| zc-tui | 0 | 2 | 3 | 0 | 45 | 1 | 9 | 51 |
| ALL | 33 | 36 | 111 | 13 | 672 | 23 | 456 | 814 |

## Files that wait, by what they wait on

62 names: 6 resolve to a skeleton, 54 to a Rust file of more than one line (there the sentence may be out of date,
or names a part that file still lacks), 2 to no one ledger row. 0 waiting sentences named only themselves.
A sentence that names several files stands under each. The last column counts the sentences of kind NOT_PORTED or
WAITS_ON_FILE in the named file's OWN header: 0 beside a file of many lines is a hint that the waiting sentence is stale
(a hint only: nothing is read or probed).

| waiting files | sentences | waits on | Rust lines today | lane list | open in its own header |
|---|---|---|---|---|---|
| 3 | 3 | crates/zc-core/src/agent/message_history.rs | 1346 | no lane | 0 |
| 3 | 3 | crates/zc-core/src/repl/node_repl_session.rs | 91 | t18 | 1 |
| 2 | 2 | crates/zc-core/src/agent/session_history_hydrator.rs | 931 | no lane | 0 |
| 2 | 2 | crates/zc-core/src/runtime/types.rs | 2588 | t23 | 0 |
| 2 | 2 | crates/zc-core/src/tool/executor/workflow_artifact.rs | 240 | no lane | 0 |
| 1 | 6 | crates/zc-core/src/runtime/methods/compact_active.rs | 2383 | no lane | 1 |
| 1 | 2 | crates/zc-core/src/runtime/internal.rs | 287 | no lane | 1 |
| 1 | 2 | crates/zc-core/src/runtime_task/workflow_notification_copy.rs | 961 | no lane | 0 |
| 1 | 1 | chat_store.rs | - | - | - |
| 1 | 1 | crates/zc-adapters/src/auth/shared_credentials.rs | 740 | no lane | 0 |
| 1 | 1 | crates/zc-adapters/src/browser/executable.rs | 741 | t18 | 1 |
| 1 | 1 | crates/zc-bootstrap/src/zcode_protocol/message_mapper.rs | 1 (skeleton) | t23 | 0 |
| 1 | 1 | crates/zc-bootstrap/src/zcode_protocol/model_mapper.rs | 1 (skeleton) | t23 | 0 |
| 1 | 1 | crates/zc-bootstrap/src/zcode_protocol/slash_commands.rs | 1 (skeleton) | t23 | 0 |
| 1 | 1 | crates/zc-cli/src/sea_playwright_runtime.rs | 1 (skeleton) | t23 | 0 |
| 1 | 1 | crates/zc-core/src/agent/compact_session.rs | 333 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/browser_client/index.rs | 1 (skeleton) | t18 | 0 |
| 1 | 1 | crates/zc-core/src/compact/index.rs | 30 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/compact/microcompact.rs | 802 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/hooks/configured_runner.rs | 729 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/hooks/runner.rs | 1522 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/mcp/index.rs | 1430 | no lane | 4 |
| 1 | 1 | crates/zc-core/src/memory/recall/selector.rs | 598 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/model/auxiliary_model_options.rs | 23 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/repl/instrument.rs | 1 (skeleton) | t18 | 0 |
| 1 | 1 | crates/zc-core/src/runtime/execution_state.rs | 221 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/helpers/model_errors.rs | 859 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/helpers/project.rs | 113 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/config.rs | 1913 | t23 | 8 |
| 1 | 1 | crates/zc-core/src/runtime/methods/context_refresh.rs | 164 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/embedded_search_branch.rs | 147 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/session_shell_environment.rs | 398 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/timeline_persistence.rs | 374 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/turn_model.rs | 558 | t23 | 0 |
| 1 | 1 | crates/zc-core/src/runtime/methods/usage_observability.rs | 804 | no lane | 1 |
| 1 | 1 | crates/zc-core/src/runtime/methods/workspace_checkpoint_persistence.rs | 499 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/session_context/parts.rs | 251 | no lane | 1 |
| 1 | 1 | crates/zc-core/src/subagent/index.rs | 12 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/subagent/tool_event_mirror.rs | 513 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/system_reminder/source.rs | 1205 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/bash_result_display.rs | 161 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/errors.rs | 337 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/impl_.rs | 992 | t18 | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/permission_responder_race.rs | 551 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/result_content_projection.rs | 109 | no lane | 1 |
| 1 | 1 | crates/zc-core/src/tool/executor/result_serialization.rs | 520 | no lane | 1 |
| 1 | 1 | crates/zc-core/src/tool/executor/timeout.rs | 801 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/validation.rs | 309 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/executor/workflow_published_artifacts.rs | 516 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/bash_read_file_state.rs | 345 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/node_repl.rs | 742 | t18 | 1 |
| 1 | 1 | crates/zc-core/src/tool/handlers/read_image.rs | 408 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/read_pdf.rs | 642 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/read_video.rs | 318 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/saved_workflows/index.rs | 25 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/handlers/workflow_script_path.rs | 41 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/index.rs | 11 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/input_normalization.rs | 349 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/model_contract.rs | 189 | no lane | 0 |
| 1 | 1 | crates/zc-core/src/tool/search/exposure.rs | 1249 | t23 | 0 |
| 1 | 1 | crates/zc-shared/src/official_mcp_auth.rs | 681 | no lane | 0 |
| 1 | 1 | step 6 | - | - | - |

### The waiting sentences (cut at 160 characters)

**crates/zc-core/src/agent/message_history.rs**
- crates/zc-core/src/runtime/helpers/compact_selection.rs:7: The runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported.
- crates/zc-core/src/runtime/helpers/runtime_reminders.rs:5: Differences: the runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported yet, so the rules read a [`ReminderHistoryEntry`]: wh
- crates/zc-core/src/subagent/listing.rs:6: Difference: the history is the runtime's message entries in the original (`RuntimeMessageEntry`, agent/message-history.ts, not ported); here the caller hands th

**crates/zc-core/src/repl/node_repl_session.rs**
- crates/zc-core/src/browser_client/manifest.rs:8: It belongs to the `js` child (`repl/node_repl_session.rs`), which is not ported.
- crates/zc-core/src/runtime/agent_runtime.rs:15: `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skel
- crates/zc-core/src/tool/handlers/node_repl.rs:7: WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`, `run`, `merge_response_meta`, `record_browser_screenshot`, `dispose`) and crates/zc-c

**crates/zc-core/src/agent/session_history_hydrator.rs**
- crates/zc-core/src/agent/read_file_state_hydrator.rs:8: The caller selects the active messages (`activeSessionMessages(.., { includeCompactPreservedSegment: false })`: after the last compaction boundary, without its 
- crates/zc-core/src/session_context/read_session_context.rs:6: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-sessio

**crates/zc-core/src/runtime/types.rs**
- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.
- crates/zc-core/src/subagent/coordinator_response.rs:9: `EnqueueSubagentMessageInput` lives in the original's runtime/types.ts; the runtime is not ported, so the type is defined here.

**crates/zc-core/src/tool/executor/workflow_artifact.rs**
- crates/zc-core/src/tool/executor/background_task_registry.rs:13: NOT PORTED: `runtimeTaskResultText` (a workflow run's serialized product via `serializeWorkflowArtifact`, `executor/workflow_artifact.rs`, an unported file of a
- crates/zc-core/src/tool/executor/background_tasks.rs:17: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notifi

**crates/zc-core/src/runtime/methods/compact_active.rs**
- crates/zc-core/src/runtime/methods/config.rs:9: [`update_config`], [`get_mode`], [`get_plan_enabled`] ([`ConfigUpdateHost`]: the config's `mode`, `planEnabled`, `language`, `outputStyle`; `needsPlanModeExitRe
- crates/zc-core/src/runtime/methods/config.rs:13: [`get_active_turn_info`] ([`ActiveTurnSource`]).
- crates/zc-core/src/runtime/methods/config.rs:14: [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`, `runtime/me
- crates/zc-core/src/runtime/methods/config.rs:19: [`notify_external_child_session_event`] ([`ChildEventHost`]: `notifyEventSinks`, notify only, never append; `mirrorSubagentInteractionEvent`, `subagent/tool-eve
- crates/zc-core/src/runtime/methods/config.rs:21: [`get_context_builder`] ([`ContextBuilderHost`]).
- crates/zc-core/src/runtime/methods/config.rs:22: [`get_pending_permission_requests`] ([`PermissionBrokerView`]).

**crates/zc-core/src/runtime/internal.rs**
- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.
- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.

**crates/zc-core/src/runtime_task/workflow_notification_copy.rs**
- crates/zc-core/src/runtime_task/notification.rs:8: the re-exports `formatWorkflowEscalationNotification`, `formatWorkflowProviderStopError`, `formatWorkflowStallNotification` and their input types;
- crates/zc-core/src/runtime_task/notification.rs:10: the table-driven `<error>` block of a workflow run stopped by a provider: when `failure.providerStop` is present the original writes `formatWorkflowProviderStop

**chat_store.rs**
- crates/zc-core/src/runtime/methods/workspace_fork.rs:14: Not ported: `forkWorkspaceAtMessage` (fork at a message, reached only by the protocol server's edit-and-retry, not by the TUI's `/fork <checkpoint>`); the fork 

**crates/zc-adapters/src/auth/shared_credentials.rs**
- crates/zc-adapters/src/mcp/oauth_credentials.rs:6: The original takes `SharedZCodeCredentialStore` (`auth/shared-credentials.ts`, lane t1/t3, not ported when this file was written).

**crates/zc-adapters/src/browser/executable.rs**
- crates/zc-adapters/src/browser/index.rs:5: WHAT IS MISSING: the default of the option `loadPlaywright`, `loadPlaywrightChromium` of `executable.rs`, which is not ported yet; here the load is always hande

**crates/zc-bootstrap/src/zcode_protocol/message_mapper.rs**
- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 

**crates/zc-bootstrap/src/zcode_protocol/model_mapper.rs**
- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 

**crates/zc-bootstrap/src/zcode_protocol/slash_commands.rs**
- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 

**crates/zc-cli/src/sea_playwright_runtime.rs**
- crates/zc-cli/src/headless_browser.rs:4: STAND-IN for one call: the managed browser runtime (`createManagedCdpBrowserRuntime` of the adapters, with sea_playwright_runtime.rs) is not ported yet, so aski

**crates/zc-core/src/agent/compact_session.rs**
- crates/zc-core/src/session_context/read_session_context.rs:6: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-sessio

**crates/zc-core/src/browser_client/index.rs**
- crates/zc-core/src/tool/handlers/node_repl.rs:7: WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`, `run`, `merge_response_meta`, `record_browser_screenshot`, `dispose`) and crates/zc-c

**crates/zc-core/src/compact/index.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/compact/microcompact.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/hooks/configured_runner.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/hooks/runner.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/mcp/index.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/memory/recall/selector.rs**
- crates/zc-core/src/memory/recall/index.rs:4: Difference: the re-export of `runMemorySelector` waits with it (`memory/recall/selector.rs`: `auxiliaryModelOptions` of `model/auxiliary_model_options.rs`, lane

**crates/zc-core/src/model/auxiliary_model_options.rs**
- crates/zc-core/src/memory/recall/index.rs:4: Difference: the re-export of `runMemorySelector` waits with it (`memory/recall/selector.rs`: `auxiliaryModelOptions` of `model/auxiliary_model_options.rs`, lane

**crates/zc-core/src/repl/instrument.rs**
- crates/zc-core/src/repl/executors.rs:13: WHOLE, but for two things that wait: the code is not instrumented (lines 45 to 50) until `instrument.rs` is ported; and no frame of kind `call` is sent, for no 

**crates/zc-core/src/runtime/execution_state.rs**
- crates/zc-core/src/runtime/methods/config.rs:24: The rest of the file has no logic of its own: plain members of the runtime (`getToolRegistry`, `getToolExecutor`, `getSessionEventStore`, `getSessionId`, `getPr

**crates/zc-core/src/runtime/helpers/model_errors.rs**
- crates/zc-core/src/runtime/methods/compact_active_helpers.rs:8: `createModelContextExceededFinishError` (model-errors.ts, not ported and not lane t2's) is here.

**crates/zc-core/src/runtime/helpers/project.rs**
- crates/zc-core/src/runtime/methods/config.rs:24: The rest of the file has no logic of its own: plain members of the runtime (`getToolRegistry`, `getToolExecutor`, `getSessionEventStore`, `getSessionId`, `getPr

**crates/zc-core/src/runtime/methods/config.rs**
- crates/zc-core/src/runtime/methods/events.rs:7: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, l

**crates/zc-core/src/runtime/methods/context_refresh.rs**
- crates/zc-core/src/runtime/methods/config.rs:9: [`update_config`], [`get_mode`], [`get_plan_enabled`] ([`ConfigUpdateHost`]: the config's `mode`, `planEnabled`, `language`, `outputStyle`; `needsPlanModeExitRe

**crates/zc-core/src/runtime/methods/embedded_search_branch.rs**
- crates/zc-core/src/runtime/methods/config.rs:14: [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`, `runtime/me

**crates/zc-core/src/runtime/methods/session_shell_environment.rs**
- crates/zc-core/src/runtime/methods/config.rs:24: The rest of the file has no logic of its own: plain members of the runtime (`getToolRegistry`, `getToolExecutor`, `getSessionEventStore`, `getSessionId`, `getPr

**crates/zc-core/src/runtime/methods/timeline_persistence.rs**
- crates/zc-core/src/runtime/methods/events.rs:7: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, l

**crates/zc-core/src/runtime/methods/turn_model.rs**
- crates/zc-core/src/runtime/methods/events.rs:7: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, l

**crates/zc-core/src/runtime/methods/usage_observability.rs**
- crates/zc-core/src/runtime/methods/events.rs:7: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, l

**crates/zc-core/src/runtime/methods/workspace_checkpoint_persistence.rs**
- crates/zc-core/src/runtime/methods/events.rs:7: Gated in place, each with its `WAITS ON:` line: `append_event` and its aggregate log (WAITS ON `record_tool_usage_from_event`, methods/usage_observability.rs, l

**crates/zc-core/src/session_context/parts.rs**
- crates/zc-core/src/session_context/read_session_context.rs:6: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-sessio

**crates/zc-core/src/subagent/index.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/subagent/tool_event_mirror.rs**
- crates/zc-core/src/runtime/methods/config.rs:19: [`notify_external_child_session_event`] ([`ChildEventHost`]: `notifyEventSinks`, notify only, never append; `mirrorSubagentInteractionEvent`, `subagent/tool-eve

**crates/zc-core/src/system_reminder/source.rs**
- crates/zc-core/src/runtime/helpers/compact_preservation.rs:7: `SYSTEM_REMINDER_PERSISTED_SOURCES` (system-reminder/source.ts, not ported) is copied here.

**crates/zc-core/src/tool/executor/bash_result_display.rs**
- crates/zc-core/src/tool/executor/result_display.rs:6: Not ported yet, so [`create_tool_result_display`] answers `None` for them: Bash (`createBashResultDisplay`, bash-result-display.ts of the command lane), the com

**crates/zc-core/src/tool/executor/errors.rs**
- crates/zc-core/src/tool/executor/permission_response.rs:4: Differences: the failed result of a denial (`createPermissionErrorResult` / `createErrorResult`, executor/errors.ts, not ported yet) is carried as the `CoreErro

**crates/zc-core/src/tool/executor/impl_.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/tool/executor/permission_responder_race.rs**
- crates/zc-core/src/tool/executor/permission_response.rs:6: The responder outcome (`PermissionResponderRaceOutcome` of permission-responder-race.ts, not ported: hooks do not run on the screen) is [`PermissionResponderOut

**crates/zc-core/src/tool/executor/result_content_projection.rs**
- crates/zc-core/src/tool/executor/result_serialization.rs:12: Not ported (see result_content_projection.rs): the `tool_reference` projection and the official CUA frame protection (no ported tool produces either), `appendHo

**crates/zc-core/src/tool/executor/result_serialization.rs**
- crates/zc-core/src/mcp/index.rs:23: The result budget (result-serialization.ts, not ported) is applied by [`serialize_mcp_tool_result`], which the entry's model formatter uses: the entry's `trunca

**crates/zc-core/src/tool/executor/timeout.rs**
- crates/zc-core/src/mcp/index.rs:15: The executor's timeout race (tool/executor/timeout.ts, not ported) runs inside the handler: the call's token is cancelled after the entry's timeout with the rea

**crates/zc-core/src/tool/executor/validation.rs**
- crates/zc-core/src/tool/executor/permission_input.rs:6: `normalizeToolExecutionInput` (tool/input-normalization.ts) and the executor's JSON Schema check (executor/validation.ts) are not ported yet: the input is norma

**crates/zc-core/src/tool/executor/workflow_published_artifacts.rs**
- crates/zc-core/src/tool/executor/background_tasks.rs:17: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notifi

**crates/zc-core/src/tool/handlers/bash_read_file_state.rs**
- crates/zc-core/src/tool/handlers/bash.rs:18: NOT YET PORTED: `applyBashReadFileStateEffects` (`bash-read-file-state.ts`, outside this brief).

**crates/zc-core/src/tool/handlers/node_repl.rs**
- crates/zc-core/src/runtime/agent_runtime.rs:15: `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skel

**crates/zc-core/src/tool/handlers/read_image.rs**
- crates/zc-core/src/tool/handlers/read.rs:4: Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`, `read-video.ts`, `read-pdf.ts` and the image processor port).

**crates/zc-core/src/tool/handlers/read_pdf.rs**
- crates/zc-core/src/tool/handlers/read.rs:4: Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`, `read-video.ts`, `read-pdf.ts` and the image processor port).

**crates/zc-core/src/tool/handlers/read_video.rs**
- crates/zc-core/src/tool/handlers/read.rs:4: Not ported yet (lanes/t1/STATUS.md): images, videos and PDF documents (`read-image.ts`, `read-video.ts`, `read-pdf.ts` and the image processor port).

**crates/zc-core/src/tool/handlers/saved_workflows/index.rs**
- crates/zc-core/src/tool/handlers/create_workflow_source.rs:9: The resolver of the `saved` and `path` sources (`resolveCreateWorkflowInput`, `resolvePathSource`, `describeResolveFailure`, `describeAvailableWorkflows`) calls

**crates/zc-core/src/tool/handlers/workflow_script_path.rs**
- crates/zc-core/src/tool/executor/background_tasks.rs:17: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notifi

**crates/zc-core/src/tool/index.rs**
- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.

**crates/zc-core/src/tool/input_normalization.rs**
- crates/zc-core/src/tool/executor/permission_input.rs:6: `normalizeToolExecutionInput` (tool/input-normalization.ts) and the executor's JSON Schema check (executor/validation.ts) are not ported yet: the input is norma

**crates/zc-core/src/tool/model_contract.rs**
- crates/zc-core/src/runtime/methods/config.rs:14: [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`, `runtime/me

**crates/zc-core/src/tool/search/exposure.rs**
- crates/zc-core/src/runtime/methods/config.rs:14: [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`, `runtime/me

**crates/zc-shared/src/official_mcp_auth.rs**
- crates/zc-contracts/src/interfaces/mcp_port.rs:19: The shared types come from `zc_shared` (`zcode_protocol`, `official_mcp_auth`, `mcp_apps`; lanes o1-o3, `official_mcp_auth.rs` not ported yet: unverified).

**step 6**
- crates/zc-core/src/repl/executors.rs:13: WHOLE, but for two things that wait: the code is not instrumented (lines 45 to 50) until `instrument.rs` is ported; and no frame of kind `call` is sent, for no 

## Sentences of kind NOT_PORTED, in full, by crate

### zc-adapters

- crates/zc-adapters/src/auth/bigmodel_oauth.rs:1: Not yet ported.
- crates/zc-adapters/src/auth/cli_oauth.rs:1: Not yet ported.
- crates/zc-adapters/src/auth/coding_plan_api_key.rs:1: Not yet ported.
- crates/zc-adapters/src/auth/zai_business_token_cache.rs:1: Not yet ported.
- crates/zc-adapters/src/browser/executable.rs:4: NOT WHOLE: `loadPlaywrightChromium`, the load of the library, is missing.
- crates/zc-adapters/src/config/schema.rs:12: `readPositiveNumber` is not ported: the TypeScript declares it and never calls it.
- crates/zc-adapters/src/exec/bash_file_output.rs:14: NOT PORTED: `diagnoseLostBashOutput` (it needs `statfs`, a libc call that the unsafe-code rule keeps out of this crate); it reports nothing.
- crates/zc-adapters/src/exec/bash_resource_telemetry.rs:5: NOT PORTED, by design: the port has no telemetry (docs/PORTING.md section 7), and the adapter option that would receive the samples (`onToolExecResource`) is not part of `NodeExecutionAdapterOptions`.
- crates/zc-adapters/src/exec/execution_adapter_types.rs:8: `onToolExecResource` (resource telemetry) is not ported (docs/PORTING.md section 7).
- crates/zc-adapters/src/exec/node_execution_adapter_process.rs:14: `trackBashResources` (resource telemetry) is not ported (docs/PORTING.md section 7).
- crates/zc-adapters/src/exec/node_execution_adapter_results.rs:5: Differences from the TypeScript: `toFailure` takes the error's message (a spawn error's `cause` is not kept: an `io/Error` is no JSON value); `emit` calls the callback directly (it is synchronous here).
- crates/zc-adapters/src/exec/node_execution_adapter_run.rs:16: The internal run options of the background lifecycle are [`RunHooks`] (see `execution_adapter_types` for the members that are not ported and why).
- crates/zc-adapters/src/fs/index.rs:19: The worker test seams (`setRipgrepWorkerFactoryForTests`, `setRipgrepTimeoutMsForTests`) are not carried.
- crates/zc-adapters/src/fs/index.rs:20: The storage fault injection hook of the TypeScript is a test seam of the storage lane and is not carried.
- crates/zc-adapters/src/http/public_egress_policy.rs:7: `createPublicEgressLookup` (the same check installed as the socket's `lookup` hook, so that the connection uses the checked addresses) is not ported: `zc_net` resolves names itself and has no lookup hook, so the check runs before the request only, and a resolver that answers differently between the check and the connection is not caught.
- crates/zc-adapters/src/mcp/index.rs:26: Differences: phase 2 runs only when [`McpRemoteOptions`] has `open_authorization_url` or `on_authorization_required` (without either nobody could show the URL; the server is `failed` with the authentication error and `oauth_authorization_failed`); the connect blocks the caller's thread for the transaction (300 s at most, or until the cancel token fires): the caller wait budget `oauthAuthorizationTimeoutMs` is not ported; the run-time OAuth recovery of a tool call (`recoverToolCallAuthorization`) is not ported; the lease directory beside the credential file is created before phase 2.
- crates/zc-adapters/src/mcp/index.rs:36: Official MCP auth, elicitation, resources and their subscriptions, MCP Apps connections, telemetry and logging are not ported.
- crates/zc-adapters/src/mcp/index.rs:47: The SDK's `resetTimeoutOnProgress: true` of `tools/call` is not ported: a progress notification does not push the request's own timeout back.
- crates/zc-adapters/src/mcp/official_auth.rs:1: Not yet ported.
- crates/zc-adapters/src/mcp/process_tree.rs:20: The options of the TypeScript (injected `kill`, `execFile`, `sleep`, `now`, `platform`) are not ported; the tests use real processes.
- crates/zc-adapters/src/model/endpoint_routing_edition/index.rs:6: That file is a vendor account feature (docs/PORTING.md section 7) and is not ported, so the port here never reroutes: every decision is `{ routed: false, url }`, the same decision the static port gives for every other URL.
- crates/zc-adapters/src/model/model_execution.rs:24: Account features (docs/PORTING.md section 7) are not ported: for a `zhipu-account` access `applyModelRequestAuth` does not strip the static authentication headers and no `apiKeyId` reaches the endpoint routing fetch; the request goes on with the configured headers and key, overlaid by the request auth when one is given.
- crates/zc-adapters/src/model/provider_endpoint_routing_options.rs:4: Difference from the TypeScript: `readZCodeJwt` (the vendor account's login token, docs/PORTING.md section 7) is not carried.
- crates/zc-adapters/src/model/runner.rs:9: The account request auth refresh (`refreshRuntimeHeadersBeforeAttempt`, the off-peak and highspeed request auth, `assertSameBoundModel`, `hasRequestAuth`) is not ported (docs/PORTING.md section 7): every attempt uses the configured headers and key.
- crates/zc-adapters/src/model/runner_debug.rs:6: The original falls back to `~/.zcodium/cli/debug` or `~/.zcodium/cli/rollout` when none is given; that fallback is not ported (no file under the home directory is written by the adapter): without a directory nothing is written.
- crates/zc-adapters/src/model/runner_generate.rs:13: Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never claims a failure (no project-token refresh, no extra attempts), there is no off-peak decision (`resolveOffPeakFailureDecision`), `RuntimeHeadersRefreshError` never arises, and the `ModelRequestAuthMissing` pass-through has no source (only the account request auth raises it).
- crates/zc-adapters/src/model/runner_options.rs:8: `shouldIncludeStreamResponseBody` reads the account access mode `start-plan`, an account feature (docs/PORTING.md section 7, `accountAccess` is not ported): it is always false, so the response body is included only when model IO is recorded.
- crates/zc-adapters/src/model/runner_runtime.rs:9: Account features (docs/PORTING.md section 7) are not ported: `accountAccess` of `ResolvedAiSdkModel` and `refreshRuntimeHeadersBeforeAttempt` of the request do not exist; every attempt uses the bound model with the configured headers and key.
- crates/zc-adapters/src/model/runner_runtime_headers.rs:4: The per-attempt refresh of runtime headers (`refreshRuntimeHeadersBeforeAttempt`) serves only account models (docs/PORTING.md section 7) and is not ported: every attempt uses the bound model, so `waitForHeaders` and the refresh branch of `resolveModelForAttempt` have no Rust form.
- crates/zc-adapters/src/model/runner_stream.rs:15: Account features (docs/PORTING.md section 7) are not ported: `AccountRequestRetry` never claims a failure (no project-token refresh, no extra attempts), there is no off-peak queue decision, and `RuntimeHeadersRefreshError` never arises; every attempt uses the configured headers and key.
- crates/zc-adapters/src/model/tool_transform.rs:12: `experimental_context` is not carried by `zc_aisdk/tools/ToolExecutionOptions`; the TypeScript passes `undefined` there whenever the caller sets no context (ZCodium sets none), so the metadata key is absent in both.
- crates/zc-adapters/src/pdf/index.rs:5: Every part ports with std, the contract's `ExecutionPort` and `zc_regex` (the original's regular expressions, same flags); nothing is left unported.

### zc-bootstrap

- crates/zc-bootstrap/src/app/create_app.rs:35: Not ported yet (original line ranges of `createZCodeApp`): 359 to 559 (ports, the model adapter), 571 to 739 (the workflow bridges), 794 to 1289 (startup completion and the app object), 1291 (the disposal of the model runtime).
- crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:7: The standalone account (Z.ai / Zhipu / BigModel login: `createSharedZCodeCredentialStore`, `AccountProviderService`, `readStandaloneAccountProviderConfigSnapshot`, `createStandaloneProviderRuntimeHeadersPort`, the credential subscription and the built-in recovery check) is not ported: the account source is always the mutable source the registry initializes fail-closed (the original's path without `options.standalone` credential store), and no provider runtime headers port is returned.
- crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:13: `parseProcessAccountProviderConfigSnapshot` (an app-server host feeding account configuration) and `syncAccountProviderConfig` belong to the account path: not ported.
- crates/zc-bootstrap/src/app/process_provider_registry_runtime.rs:15: The built-in refresh callbacks of `options.standalone` are not taken: no remote refresh is configured in this build (the original's de-Zhipu CLI has none either).
- crates/zc-bootstrap/src/app/provider_registry_model_runtime.rs:14: docs/PORTING.md section 7: the branch that forwards `requestDependencies.requestAuth` for a `zhipu-account` provider in `off-peak` or `highspeed` mode is not ported; without it no request auth source is forwarded for any provider.
- crates/zc-bootstrap/src/app/session_facade.rs:14: MISSING: the resource `browser_session` of the close: `AgentRuntime/close_browser_session` is compiled out until the node REPL is ported.
- crates/zc-bootstrap/src/app/session_store.rs:7: `isClosableSessionStore` and `asInputHistoryStore` are the same kind of test and are NOT PORTED yet: no part of the port that stands asks them.

### zc-cli

- crates/zc-cli/src/cli_types.rs:14: PARTIAL: the members of the commands that are not ported yet.
- crates/zc-cli/src/env.rs:9: Its debug and tip output (`DOTENV_CONFIG_DEBUG`, `DOTENV_CONFIG_QUIET`) is not ported.
- crates/zc-cli/src/provider_runtime_env.rs:12: `createCliProviderRefreshReporter` prints the built-in refresh events; no remote refresh exists in this build (the original's de-Zhipu CLI also stopped the CDN source), so it is not ported.

### zc-contracts

- crates/zc-contracts/src/events/in_memory_session_event_store.rs:13: `SessionEvent` is lane o4's (`events/session_events.rs`, not written yet): the field names used here (`session_id`, `sequence_number`, `turn_id`, `type_`) are unverified.
- crates/zc-contracts/src/events/session_event_retention.rs:11: `SessionEvent` and `SessionEventType` are lane o4's (`events/session_events.rs`, not written yet): the field names used here (`type_`, `payload`) are unverified.
- crates/zc-contracts/src/interfaces/off_peak_port.rs:10: The two type-guard predicates `isOffPeakQuotaFailure` and `isOffPeakEligibilityFailure` are behaviour and are left out; a caller matches on [`OffPeakCreateOutcome/Failed`] and its `error_category`.
- crates/zc-contracts/src/tools/todo.rs:5: The commented-out "at most one in_progress" refinement of the TypeScript is not carried over (it is dead code there).
- crates/zc-contracts/src/tracing/tracer.rs:12: The `AsyncLocalStorage` of trace contexts is not ported; the context is an explicit parameter (lane q3 decision C1, lanes/q3/API.md "tracer").

### zc-core

- crates/zc-core/src/browser_client/manifest.rs:7: NOT WHOLE: `createBrowserApiProxy` is a JavaScript `Proxy` around the objects that the model's code holds.
- crates/zc-core/src/index.rs:5: A re-export whose target file is still a one-line skeleton, or whose items stand gated in place there, is gated here in place with `WAITS ON:`.
- crates/zc-core/src/mcp/index.rs:8: The official CUA projection (`officialCuaServerNames`, the `computer-use` names and aliases, `permissionCapabilityGroup`, `modelContentProtection`, the `title` field of `get_app_state`), the host node_repl budget and scope, plugin UI presentation (`pluginId`, `ui`) and provider visibility of app-only tools are not ported: stage 1 has only stdio servers the user declared, no plugins and no MCP Apps.
- crates/zc-core/src/mcp/index.rs:38: Still not carried on that path: the CUA `title` input field, the CUA and host node_repl result budgets, the node_repl `system` scope.
- crates/zc-core/src/permission/broker.rs:13: A thrown `CoreError` is `PortError/Failed` with the error's `type` as `name` (`configuration_error`, `invalid_state_transition`, `permission_timeout`; every CoreError is of class `Error`, the type is what tells them apart) and the same message; its `context` is not carried (`PortError` has no field for it).
- crates/zc-core/src/repl/executors.rs:45: OPEN, NOT BUILT: a child that loops after the host's end lives on; that needs the death signal.
- crates/zc-core/src/repl/node_repl_session.rs:4: NOT HERE YET: `NodeReplWriteSink` (it holds a function), `NodeReplSessionOptions`, `NodeReplSession`.
- crates/zc-core/src/runtime/agent_runtime.rs:45: Not ported (PORTING.md section 7): `agentTelemetry` (`RuntimeTelemetryFacade`, telemetry); `configureOffPeakRuntime` / `controlOffPeakExecution` (off-peak, a Z.ai account feature: `controlOffPeakExecution` answers that off-peak execution is not available, and the constructor keeps `deps.onOffPeakLifecycleEvent` unused).
- crates/zc-core/src/runtime/helpers/compact.rs:5: Differences: the functions are generic over [`CompactRuntimeEntry`](super/compact_selection/CompactRuntimeEntry) (the runtime history is not ported).
- crates/zc-core/src/runtime/helpers/compact_selection.rs:14: The logger of the truncation retry is not ported (no logging in the port's screen).
- crates/zc-core/src/runtime/helpers/gen_ui_output.rs:5: A thrown error of `getGenUiOutputDirectory` (`SharedError`) or of the file system is a `RuntimeError` with the same message, so its JS error name is not kept.
- crates/zc-core/src/runtime/helpers/index.rs:5: A glob re-export of a module that is still a one-line skeleton is an unused import, so the line of each barrel entry is added when its file is ported.
- crates/zc-core/src/runtime/helpers/project_memory_agent.rs:8: `causation` stays `None`: the runtime's agent telemetry is not ported (PORTING.md section 7, telemetry).
- crates/zc-core/src/runtime/helpers/project_memory_dream.rs:5: Deviations: `source: "dream"` is the one-variant enum `ProjectMemoryUpdateSource`; the telemetry wrapper of `executeProjectMemoryDream` is not ported (PORTING.md section 7); `run_project_memory_dream` returns `Result` (the original's synchronous throw of the capture rejects its promise); the memory agent's tool call is handed to `collect_dream_touched_paths` as a `ModelToolCall` built from the executable call (`id`, `name`, `input`), as R-T8-11 fixes its parameter.
- crates/zc-core/src/runtime/helpers/project_memory_extraction.rs:13: The agent telemetry wrapper of `executeProjectMemoryExtraction` is not ported (PORTING.md section 7, telemetry).
- crates/zc-core/src/runtime/helpers/project_memory_recall.rs:16: The agent telemetry wrapper (`agentTelemetry.detached(..).run`) is not ported (PORTING.md section 7, telemetry).
- crates/zc-core/src/runtime/helpers/project_memory_recall.rs:17: The Rust callees (`getMemoryRecallManifest`, `runMemorySelector`, `readRecalledMemories`) do not fail (a failure selects or reads nothing), so the original's `catch` branch and `isAbortError` have no input and are not carried.
- crates/zc-core/src/runtime/helpers/rewind.rs:7: Not ported (the screen has no conversation rewind and no compaction, so nothing reaches them): `selectCheckpointForMessage`, `selectCheckpointsForMessages`, `selectCheckpointForMessages`, `activeSuffixMessageIdsForRewind`, `buildMessageRewindEvaluationItems`, `buildRewindEvaluationItems`, `formatConversationRewindNoticeBody`, `formatWorkspaceForkAtMessageNoticeBody`, `formatConversationForkNoticeBody`.
- crates/zc-core/src/runtime/helpers/runtime_tools.rs:21: `agentTelemetry` / `agentTelemetryActorKind` are `None` (PORTING.md section 7: telemetry is not ported; `AgentRuntimeInternal` holds no facade).
- crates/zc-core/src/runtime/internal.rs:14: Not ported (PORTING.md section 7, telemetry): `agentTelemetry` (`RuntimeTelemetryFacade`).
- crates/zc-core/src/runtime/methods/compact_active.rs:13: Not ported, because the port's screen has none of them: MCP initialisation, tool search and deferred tools (the tool announcement and discovered tools; `preCompactDiscoveredTools` is always empty), media projection and the media-too-large retry (the screen sends no media), output-token continuation entries, session events, logging and telemetry.
- crates/zc-core/src/runtime/methods/compact_active_helpers.rs:5: Differences: `persistCompactTimelineEvent` and `buildCompactSummaryRequestMessages` belong to the runtime and the provider-request builder, which are not ported; the caller of [`super/compact_active/compact_active_conversation`] persists the timeline and builds the request messages.
- crates/zc-core/src/runtime/methods/compact_summary_model_request.rs:11: Logical call ids, invocation context, status sink and the fallback's log line are not ported (no telemetry in the port).
- crates/zc-core/src/runtime/methods/goal_summary_title.rs:9: Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.
- crates/zc-core/src/runtime/methods/model.rs:10: `modelCall.actorKind` comes from `this.agentTelemetry`, which is not ported (PORTING section 7): the field is left out.
- crates/zc-core/src/runtime/methods/session_title.rs:10: Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.
- crates/zc-core/src/runtime/methods/subagent.rs:15: Not ported here (named): the child runtime itself (`createDefaultSubagentPort`, `runExploreAgent`: the chat screen runs a child as one more run of its turn loop, `polybius/chat_subagent`), the MCP access of a child (the screen borrows the parent's MCP tools by name), the computer-use validation and the official computer-use skills' exclusion from the filtered skill port (no computer use on the screen), the persistent agent memory, the off-peak and model override factories.
- crates/zc-core/src/runtime/methods/subagent_messages.rs:4: Not ported here: `enqueueSubagentMessage` (the runtime command `subagent-message` with its branch generation and priority `next`) and `persistSubagentMessageCommand` (the synthetic user notice of source `subagent_message`).
- crates/zc-core/src/runtime/methods/target_completion_verification.rs:10: The agent telemetry wrapper (`runTargetCompletionVerificationWithTelemetry`) is not ported (PORTING.md section 7, no telemetry): `execute()` runs directly.
- crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs:3: Not ported (PORTING.md section 7, no telemetry): the caller, `target_completion_verification/verify_active_target_completion_for_continuation`, runs the verification directly.
- crates/zc-core/src/runtime/methods/title_generation_sidecar.rs:11: Not ported (PORTING.md section 7, telemetry): `agentTelemetry.detached(..)` around the request in `generateTitleCandidate` (span, result type, finish); the request itself and its events are ported.
- crates/zc-core/src/runtime/methods/turn.rs:20: Not ported (project decisions): `prepareOffPeakTurn` / `offPeakTurn.release`, the `agentTelemetry` turn wrapper, `runWithContextAsync` (the body runs directly).
- crates/zc-core/src/runtime/methods/turn_model_step.rs:9: `this.agentTelemetry.step(...)` is not ported (PORTING.md section 7, telemetry): `run_model_backed_turn_step` keeps the original's try/catch shape and the classification of the result (`step_finish_reason_of`), without a telemetry sink.
- crates/zc-core/src/runtime/methods/turn_output_token_continuation.rs:6: Not ported yet: the functions over the runtime's request entries and message history (`appendTurnRequestEntries`, `commitAssistantToTurnRequest` and the rest), which need the agent runtime; the chat screen's loop keeps its history as reply parts and appends the continuation prompt itself.
- crates/zc-core/src/runtime/methods/turn_stop.rs:6: `state.model` is never absent in the Rust loop state (`Arc<dyn Model>`), so the two "requires the loop Model" throws cannot happen and are not written.
- crates/zc-core/src/runtime/methods/usage_observability.rs:6: Not written yet: `recordModelUsageFact` and `modelUsageId`.
- crates/zc-core/src/runtime/methods/workspace_generate_text.rs:3: Not ported: the operation telemetry of `generateWorkspaceText` (`this.agentTelemetry.detached` with its `setResultType` / `finishCompleted` / `finishCancelled` / `finishFailed` calls): docs/PORTING.md section 7, no telemetry.
- crates/zc-core/src/runtime/off_peak/lifecycle.rs:4: Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): its types are kept as plain data, its behaviour is not ported.
- crates/zc-core/src/runtime/off_peak/lifecycle.rs:7: Not ported: `OffPeakLifecycleError`, `TicketWaiter`, the constructor's dependencies and every transition (`retainIdleModelRound`, `mainEnded`, `workChanged`, `ticketExpired`, `replaceTicket`, `waitForTicket`, `takeOver`, `cancel` and the private helpers); nothing in the port creates a lifecycle, so no `OffPeakLifecycle` value exists at run time.
- crates/zc-core/src/runtime/off_peak/model_binding.rs:6: The original's module `WeakMap` of bindings is filled only by `OffPeakTicketAuthority`, which is not ported (dynamic credentials, ticket renewal, the per-request ticket record), so the map is always empty and the lookup always answers `None`.
- crates/zc-core/src/runtime/off_peak/runtime.rs:14: The class's methods (`refreshWork`, `cancel`, `replaceTicket`, the registry subscription) are not ported.
- crates/zc-core/src/runtime/permission_grant_recovery.rs:1: Port of `apps/zcode-cli/packages/core/src/runtime/permission-grant-recovery.ts` (14 lines): the recovery action of a permission grant whose transaction is committed but whose event is not yet published.
- crates/zc-core/src/session_context/parts.rs:4: Deviation from one to one: `"input" in part.state` holds for every tool state of the contracts (each carries `input`), so the input line is always written, as in the original.
- crates/zc-core/src/session_context/read_session_context.rs:5: Not ported yet: `buildSessionContextMaterial` (the cleaned transcript of a saved session: message snippets, query scoring, transcript chunks, the local and lite selections).
- crates/zc-core/src/subagent/profile.rs:31: Plugin agents (`loadPluginAgentTemplates`, `resolvePluginAgentProfiles`) are not ported: the screen has no plugins.
- crates/zc-core/src/subagent/runner.rs:1: Port of `apps/zcode-cli/packages/core/src/subagent/runner.ts`, in part: what SendMessage to a local agent answers (`sendMessageToLocalAgent`'s texts and records): the pending message made from the request (`createRuntimeTaskPendingMessage`), the success for each delivery (`createSendMessageSuccess`) and the failure (`createSendMessageFailure`) with the refusal texts; and the tools a profile's launch allows (`resolveAllowedTools`, BRIEF-17).
- crates/zc-core/src/subagent/runner.rs:7: Not ported here: the runner itself (the port's launch, run, start, task lookups, stop, the delivery to a running agent, the resume of an ended one, the background completion and its files, the watchdog).
- crates/zc-core/src/tool/executor/background_task_registry.rs:9: The other snapshot kinds of the original (a subagent's, a workflow's, a workflow run's) are not ported with it: their tools are not ported; their fields (`description`, `name`, `output`) are therefore never present here.
- crates/zc-core/src/tool/executor/background_tasks.rs:15: The dependencies are [`BackgroundTaskTrackerDeps`] (the original's `ToolExecutorDeps`, of which the tracker reads these fields); the logger calls are not ported (no logger port).
- crates/zc-core/src/tool/executor/batch_runner.rs:12: The commented-out skip of the original (after a blocking failure) is not carried over.
- crates/zc-core/src/tool/executor/permission_capability.rs:8: `resolveToolCallCapabilityFlags` and `resolveRuntimePermissionContext` need the executor's dependencies (not ported); the chat screen builds the context itself.
- crates/zc-core/src/tool/executor/result_content_projection.rs:6: Not ported (no tool of the port produces what they handle, and the screen runs no hooks): `projectToolReferenceContent` (ToolSearch's `tool_reference` blocks), the official CUA frame projection (`projectOfficialCuaStructuredContent`, `OfficialCuaFrameContractError`), and the hook appenders (`appendHookToStringContent`, `appendHookToPersistedArtifactPreview`, `appendHookWithoutReorderingStructuredContent`, `projectHookAugmentedModelContent`, `isPersistedArtifactPreview`).
- crates/zc-core/src/tool/executor/telemetry.rs:4: Not ported by rule (PORTING.md section 7, no telemetry): the types stay (`ToolExecutionSpanWriter` of the contracts, `deps.agent_telemetry`), the behaviour does not.
- crates/zc-core/src/tool/handlers/bash.rs:7: No command telemetry (docs/PORTING.md section 7): `context.telemetry` has no Rust field, so `startBashCommandTelemetry`, `finishBashCommandTelemetry`, `commandCategory` and `commandShellKind` (which exist only to feed it) are not ported.
- crates/zc-core/src/tool/handlers/edit.rs:12: Not carried: `stampMemoryOriginSessionId` (memory files under the session's memory root, which the chat screen does not set), the execution telemetry (a non-enumerable `perf` that no model text or display reads).
- crates/zc-core/src/tool/handlers/read_session_context.rs:10: Not ported yet, with the reason: what follows a session the store has.
- crates/zc-core/src/tool/handlers/skill.rs:7: Not carried: `recordSkillTelemetryMetadata` (the port has no telemetry).
- crates/zc-core/src/tool/handlers/task_output.rs:12: NOT PORTED: `formatPersistedModelContent` (`ToolEntry` has no field for it; the screen does not persist large results) and the entry's `outputSchema` beyond the declaration.
- crates/zc-core/src/tool/handlers/webfetch_content.rs:6: `maybePersistRawContent` is not ported: the tool context has no artifact store port yet, so a large page is never stored and `artifactUri` / `artifactPath` stay absent.
- crates/zc-core/src/tool/handlers/webfetch_processing.rs:5: Differences: the model call goes through the context's `ToolModelPort` (one user message, no tools, the output limit `min(4096, max)`; the lowest reasoning level of `auxiliaryModelOptions` is the port's business); the model invocation metadata (`runWithModelInvocationContext`: query source `web_fetch_processing`) is not carried, the port has no telemetry.
- crates/zc-core/src/tool/handlers/write.rs:9: Not carried: `stampMemoryOriginSessionId` (it changes a memory file's frontmatter, and only under the session's memory root, which the chat screen does not set: content is written as given), the execution telemetry (`attachToolExecutionTelemetry` adds a non-enumerable `perf` that no model text or display reads).

### zc-cua

- crates/zc-cua/src/index.rs:4: The library of the original is the same stub: this file leaves nothing out.

### zc-dwf

- crates/zc-dwf/src/projections.rs:4: Not ported, by docs/PORTING.md section 7: every item this barrel re-exports is part of the JavaScript workflow analyzer (the `AnalysisCore` types and its JSON codec, the site, causality, control-flow, handoff and actor graph projections, their reducers, Mermaid and text serializers, the facade `.d.ts` texts and the artifact registry).
- crates/zc-dwf/src/runtime/index.rs:4: Not ported, by docs/PORTING.md section 7: the barrel re-exports the harness entry (`runWorkflowScript`), the child process entry (`childMain`, `renderChildEntry`), the entry file writer (`writeChildEntryFile`, `workflowRunsDir`) and the parent/child wire protocol types (`ChildMessage`, `ParentMessage`, ...).

### zc-shared

- crates/zc-shared/src/channels.rs:9: Per-entry comments are carried where the TypeScript wrote them in English (and translated for the small channel objects); the Chinese one-line descriptions of the large objects are not carried.
- crates/zc-shared/src/coding_plan_subscription.rs:14: Not kept (no consumer in the port): the purchase, preview, payment, agreement, Stripe, PayPal and enterprise order request / response interfaces, the static product / team product / billing discount configuration types, the start plan and manual claim plan types, and the `CodingPlanPayType` / `CodingPlanOverseasPaymentChannel` / `EnterpriseCodingPlan*` unions.
- crates/zc-shared/src/highspeed.rs:4: docs/PORTING.md section 7 and the lane brief keep no behaviour of Z.ai account features: the constants, the wire schemas and the types other files or the message data need are here; the provider id helpers (`resolveHighspeedProviderId`, `isHighspeedProviderId`, `resolveHighspeedDrawProviderId`) and the private lookup map behind them are not ported.
- crates/zc-shared/src/rewards_bridge.rs:4: `installRewardsPageBridge` is not ported: it is a JavaScript function that the preload serializes into the web page's main world (it installs `window.zcodeBridge`); it has no Rust counterpart, and PORTING.md section 7 keeps Z.ai account behaviour out of the port.
- crates/zc-shared/src/sqlite_migrations/backup.rs:5: The free-space check before writing (`statfs`, then skipping a volume whose free space is below the size estimate) is not ported: there is no safe free-space API in the dependency set, and zc-shared may not call libc directly.
- crates/zc-shared/src/test_ids.rs:6: Difference from the TypeScript: the per-constant UI descriptions (one Chinese doc comment per id naming the element it marks) are not carried over; the section comments are kept and translated, and every value is byte-identical.

### zc-tui

- crates/zc-tui/src/app_shiki_diff_view.rs:4: NOT HERE: the colours themselves come from `app_shiki_highlighter`, whose tokenizer the host has to supply; without one every line stays in the text colour, as after a failure of the original's library.
- crates/zc-tui/src/app_shiki_highlighter.rs:4: NOT HERE: the tokenizer.
- crates/zc-tui/src/index.rs:4: NOT WRITTEN: the re-export of `run_tui` (line 1 of index.ts, `export { runTui } from "./tui.js"`).

## Sentences of kind WAITS_ON_OWNER, by what they name

The kind says the sentence RESTS ON a decision, a ban or a ruling. Most are settled and nothing waits.

### by decision (10 sentences, 10 files)

- crates/zc-core/src/runtime/helpers/compact_selection.rs:7: The runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported.
- crates/zc-core/src/runtime/helpers/runtime_reminders.rs:5: Differences: the runtime's message history (`RuntimeMessageEntry`, agent/message-history.ts) is not ported yet, so the rules read a [`ReminderHistoryEntry`]: wh
- crates/zc-core/src/subagent/listing.rs:6: Difference: the history is the runtime's message entries in the original (`RuntimeMessageEntry`, agent/message-history.ts, not ported); here the caller hands th
- crates/zc-adapters/src/auth/bigmodel_oauth.rs:2: Not ported by decision: the login of the Zhipu / BigModel account service (no account code and no connection to that service in this project).
- crates/zc-adapters/src/auth/cli_oauth.rs:2: Not ported by decision: the CLI login of the Z.ai / BigModel account service (no account code and no connection to that service in this project).
- crates/zc-adapters/src/auth/coding_plan_api_key.rs:2: Not ported by decision: the coding plan API key of the Z.ai / BigModel account service (no account code and no connection to that service in this project).
- crates/zc-adapters/src/auth/index.rs:2: The account-service modules (`bigmodel-oauth`, `coding-plan-api-key`, `cli-oauth`) are not ported by decision and are not re-exported.
- crates/zc-adapters/src/auth/shared_credentials.rs:5: Not ported by decision (the login of the Z.ai / Zhipu / BigModel account service; no account code in this project): `clearZaiLoginCredentials`, `saveZaiLoginCre
- crates/zc-adapters/src/auth/zai_business_token_cache.rs:2: Not ported by decision: the business token cache of the Z.ai account service (no account code and no connection to that service in this project).
- crates/zc-adapters/src/mcp/official_auth.rs:2: Not ported by decision: the whole file injects Z.ai account identity headers into the official MCP servers of that account service (no account code in this proj

### coordinator, no id (6 sentences, 6 files)

- crates/zc-core/src/browser_client/manifest.rs:8: It belongs to the `js` child (`repl/node_repl_session.rs`), which is not ported.
- crates/zc-core/src/runtime/agent_runtime.rs:15: `close_browser_session`: `dispose_node_repl_session` (tool/handlers/node_repl.rs), itself gated on crates/zc-core/src/repl/node_repl_session.rs (a one-line skel
- crates/zc-core/src/tool/handlers/node_repl.rs:7: WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`, `run`, `merge_response_meta`, `record_browser_screenshot`, `dispose`) and crates/zc-c
- crates/zc-adapters/src/config/file_config_adapter.rs:8: The plugin id migration that the original WRITES BACK into the file at load (`migratePluginConfigInFile` + `persistPluginConfigMigration`, temp file + rename, m
- crates/zc-bootstrap/src/model_config.rs:5: DEVIATION, the identifying headers (the coordinator's ruling): this program does not present itself as the original, names no address of the original's vendor a
- crates/zc-shared/src/openrouter_attribution.rs:4: Deviation (the coordinator's ruling: a model request carries nothing that identifies the program): the original adds `X-OpenRouter-Title: ZCode` and `X-OpenRout

### owner (7 sentences, 5 files)

- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 
- crates/zc-core/src/runtime/helpers/runtime_tools.rs:9: `enqueue_background_task_notification` of the executor's options WAITS ON `crate/runtime/methods/background_notifications/enqueue_background_task_notification` 
- crates/zc-services/src/data_root/initializer.rs:12: A data root that exists WITHOUT a marker file is adopted: the marker is written in place, nothing is moved, whatever the action says.
- crates/zc-services/src/data_root/initializer.rs:17: No old data root is looked for (`migration/LEGACY_DATA_ROOT_DIR_NAMES` is empty).
- crates/zc-services/src/data_root/migration.rs:9: [`LEGACY_DATA_ROOT_DIR_NAMES`], the old root names looked for under a base directory, is EMPTY: this program never reads, copies or moves a directory of the ori
- crates/zc-services/src/data_root/migration.rs:13: A target root without a marker file is adopted, not backed up out of the way: the marker is written in place and the staged copy is dropped, as for a root that 
- crates/zc-tui/src/index.rs:6: The owner decides how the two are told apart; until then this file is partial by that one export.

### ban (6 sentences, 5 files)

- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.
- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.
- crates/zc-cli/src/command_center/create.rs:4: LEFT OUT, banned by the owner (the vendor's account service): the bodies of `/login` and `/logout` with their helpers in login-flow.ts, and the question `isLogi
- crates/zc-cli/src/command_center/types.rs:8: Banned by the owner, so absent: the types and dependencies of the vendor's account service (`CommandCenterLogin*`, `CommandCenterBigmodelLogin*`, `CommandCenter
- crates/zc-cli/src/prompt_command.rs:18: LEFT OUT, each an error that says so ([`NOT_PORTED`]): `/login` and `/logout` (banned by the owner).
- crates/zc-shared/src/plugin_marketplaces.rs:3: Deviation (the owner bans every connection to the original's vendor): the original's list also holds the vendor's own marketplace, [`ZCODE_OFFICIAL_PLUGIN_MARKE

### R-T14-1 (5 sentences, 5 files)

- crates/zc-core/src/tool/handlers/node_repl.rs:7: WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (`NodeReplSession`, `run`, `merge_response_meta`, `record_browser_screenshot`, `dispose`) and crates/zc-c
- crates/zc-core/src/tool/handlers/amend_workflow.rs:9: The analyzer is reached through `analyze_script` (ruling R-T14-1).
- crates/zc-core/src/tool/handlers/create_workflow.rs:11: The analyzer is reached through `analyze_script` (ruling R-T14-1).
- crates/zc-core/src/tool/handlers/fill_workflow_hole.rs:11: The analyzer is reached through `analyze_script` (ruling R-T14-1).
- crates/zc-core/src/tool/handlers/save_workflow.rs:10: The analyzer is reached through `analyze_script` (ruling R-T14-1).

### R-ROOT-5 (4 sentences, 3 files)

- crates/zc-core/src/runtime_task/notification.rs:8: the re-exports `formatWorkflowEscalationNotification`, `formatWorkflowProviderStopError`, `formatWorkflowStallNotification` and their input types;
- crates/zc-core/src/runtime_task/notification.rs:10: the table-driven `<error>` block of a workflow run stopped by a provider: when `failure.providerStop` is present the original writes `formatWorkflowProviderStop
- crates/zc-cli/src/main_.rs:10: The data root initializer adopts a root without a marker file (ruling R-ROOT-5, see zc_services/data_root/initializer).
- crates/zc-services/src/data_root/types.rs:8: Deviation (ruling R-ROOT-5, lanes/t23/STATUS.md): an unowned root whose marker file is MISSING is adopted in place ([`DataRootInitializedBy/Adoption`]).

### D9.3 (3 sentences, 3 files)

- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 
- crates/zc-core/src/runtime/helpers/rewind.rs:15: Deviation (coordinator's decision D9.3): a notice lists a file the restore refused as `refuse <path>` beside the original's `restore <path>` and `delete <path>`
- crates/zc-core/src/runtime/methods/workspace_fork.rs:7: DEVIATION (coordinator's decision D9.3): before a file is written or removed, its state on disk must be the one the checkpoint left (`checkpoint_after_state`, f

### R-ROOT-1 (3 sentences, 3 files)

- crates/zc-core/src/tool/executor/background_task_registry.rs:13: NOT PORTED: `runtimeTaskResultText` (a workflow run's serialized product via `serializeWorkflowArtifact`, `executor/workflow_artifact.rs`, an unported file of a
- crates/zc-core/src/tool/executor/background_tasks.rs:17: NOT PORTED (their tools and ports are not ported): the subagent branch (Agent and Task calls with `async_launched`, `subagentPort` snapshots, the already-notifi
- crates/zc-bootstrap/src/workspace_hook_trust_cli.rs:6: The configuration of a workspace is found under this program's project names first and under the original's second (`zc_shared/project_names`, ruling R-ROOT-1).

### R-ROOT-3 (3 sentences, 3 files)

- crates/zc-core/src/agent/read_file_state_hydrator.rs:8: The caller selects the active messages (`activeSessionMessages(.., { includeCompactPreservedSegment: false })`: after the last compaction boundary, without its 
- crates/zc-core/src/session_context/read_session_context.rs:6: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-sessio
- crates/zc-bootstrap/src/app/workspace_hook_review_mutation.rs:11: The project's file has two names here (ruling R-ROOT-3, zc-shared `project_names`): the one of this program is read first, the original's else, and the write go

### R-T23-25 (3 sentences, 3 files)

- crates/zc-core/src/runtime/methods/config.rs:4: The runtime the original's functions take as `this` (`AgentRuntimeInternal`, `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.
- crates/zc-core/src/subagent/coordinator_response.rs:9: `EnqueueSubagentMessageInput` lives in the original's runtime/types.ts; the runtime is not ported, so the type is defined here.
- crates/zc-bootstrap/src/log_retention.rs:4: DEVIATION in form (ruling R-T23-25): the original asks at run time whether the factory object has a function `scheduleLogRetentionCleanup`.

### R-T23-2 (7 sentences, 2 files)

- crates/zc-core/src/runtime/methods/config.rs:9: [`update_config`], [`get_mode`], [`get_plan_enabled`] ([`ConfigUpdateHost`]: the config's `mode`, `planEnabled`, `language`, `outputStyle`; `needsPlanModeExitRe
- crates/zc-core/src/runtime/methods/config.rs:13: [`get_active_turn_info`] ([`ActiveTurnSource`]).
- crates/zc-core/src/runtime/methods/config.rs:14: [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`, `runtime/me
- crates/zc-core/src/runtime/methods/config.rs:19: [`notify_external_child_session_event`] ([`ChildEventHost`]: `notifyEventSinks`, notify only, never append; `mirrorSubagentInteractionEvent`, `subagent/tool-eve
- crates/zc-core/src/runtime/methods/config.rs:21: [`get_context_builder`] ([`ContextBuilderHost`]).
- crates/zc-core/src/runtime/methods/config.rs:22: [`get_pending_permission_requests`] ([`PermissionBrokerView`]).
- crates/zc-cli/src/bootstrap_loader.rs:1: STAND-IN, not a port: to be replaced by create_app.rs (crates/zc-bootstrap/src/app/create_app.rs; ruling R-T23-2, lanes/t23/STATUS.md).

### BRIEF-13 (2 sentences, 2 files)

- crates/zc-core/src/runtime/methods/workspace_fork.rs:14: Not ported: `forkWorkspaceAtMessage` (fork at a message, reached only by the protocol server's edit-and-retry, not by the TUI's `/fork <checkpoint>`); the fork 
- crates/zc-core/src/mcp/image_normalization.rs:5: Not ported (MCP stage 1 of the chat screen, lanes/t2/BRIEF-13.md decision O4: an image in a result reaches the model as the stored text placeholder `[Attached <

### BRIEF-24 (2 sentences, 2 files)

- crates/zc-core/src/runtime/deps.rs:14: Not re-exported yet (the source item does not exist yet; the owner is named): `createConfiguredHookRunner`, `createInMemoryHookRunner` (hooks/configured_runner.
- crates/zc-tui/src/app_tool_components.rs:11: Deviation ordered by the user (BRIEF-24, 2026-12-02): the screen draws the rows of the tools of [`shows_full_output`] (Bash, TaskOutput) with [`screen_tool_part

### R-T10-12 (2 sentences, 2 files)

- crates/zc-bootstrap/src/zcode_protocol/session_mapper.rs:4: Not ported yet: the snapshot half (`buildSessionSnapshot`, `mapSessionSettings`, `mapSessionInfo`, `mapSessionProjection`, `resolveSessionContextUsage`, goals, 
- crates/zc-core/src/runtime/methods/runtime_command_active_loop.rs:8: GATED AS ONE STATEMENT (ruling R-T10-12): the `SubagentMessage` arm, WAITS ON `crate/runtime/methods/subagent_messages/on_runtime/persist_subagent_message_comma

### R-T5-15 (2 sentences, 2 files)

- crates/zc-cli/src/headless_browser.rs:4: STAND-IN for one call: the managed browser runtime (`createManagedCdpBrowserRuntime` of the adapters, with sea_playwright_runtime.rs) is not ported yet, so aski
- crates/zc-core/src/runtime/methods/runtime_command_generation.rs:5: Differences from the TypeScript: the original's `this`/`runtime: AgentRuntimeInternal` is `runtime: &AgentRuntime` (ruling on R-T5-15); the fields are read unde

### R-T5-21 (2 sentences, 2 files)

- crates/zc-core/src/session_context/read_session_context.rs:6: It needs the session's active messages (`activeSessionMessages` of agent/session-history-hydrator.ts with `compactActiveSessionMessages` of agent/compact-sessio
- crates/zc-core/src/runtime/methods/turn_loop.rs:16: `refreshOffPeakTurnAfterTakeover` is not ported (ruling R-T5-21).

### decision O4 (2 sentences, 2 files)

- crates/zc-adapters/src/browser/index.rs:5: WHAT IS MISSING: the default of the option `loadPlaywright`, `loadPlaywrightChromium` of `executable.rs`, which is not ported yet; here the load is always hande
- crates/zc-core/src/mcp/index.rs:26: An image block becomes its stored text `[Attached <mime>: MCP image]` in the model text (decision O4): the screen sends no media.

### decision O5 (2 sentences, 2 files)

- crates/zc-adapters/src/mcp/oauth_credentials.rs:6: The original takes `SharedZCodeCredentialStore` (`auth/shared-credentials.ts`, lane t1/t3, not ported when this file was written).
- crates/zc-core/src/mcp/index.rs:5: `registerMcpTools(registry, ...)` is [`mcp_tool_entries`]: the core has no `ToolRegistry` (tool/registry.rs), so the entries are returned and the screen registe

## The 30 Rust files of 2 to 10 lines, each with its whole header

The audit (lanes/t24/PORT-AUDIT.md) lists 28: it leaves out the rows of class JS.

### crates/zc-adapters/src/auth/bigmodel_oauth.rs

3 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/auth/bigmodel-oauth.ts. Kinds: WAITS_ON_OWNER, NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/auth/bigmodel-oauth.ts` (109 lines). Not yet ported.
    Not ported by decision: the login of the Zhipu / BigModel account service (no account code
    and no connection to that service in this project).

### crates/zc-adapters/src/auth/cli_oauth.rs

3 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/auth/cli-oauth.ts. Kinds: WAITS_ON_OWNER, NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/auth/cli-oauth.ts` (266 lines). Not yet ported.
    Not ported by decision: the CLI login of the Z.ai / BigModel account service (no account
    code and no connection to that service in this project).

### crates/zc-adapters/src/auth/coding_plan_api_key.rs

3 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/auth/coding-plan-api-key.ts. Kinds: WAITS_ON_OWNER, NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/auth/coding-plan-api-key.ts` (233 lines). Not yet ported.
    Not ported by decision: the coding plan API key of the Z.ai / BigModel account service (no
    account code and no connection to that service in this project).

### crates/zc-adapters/src/auth/index.rs

8 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/auth/index.ts. Kinds: WAITS_ON_OWNER.

    Port of `apps/zcode-cli/packages/adapters/src/auth/index.ts` (7 lines): the re-exports of
    the auth directory. The account-service modules (`bigmodel-oauth`, `coding-plan-api-key`,
    `cli-oauth`) are not ported by decision and are not re-exported.

### crates/zc-adapters/src/auth/zai_business_token_cache.rs

3 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/auth/zai-business-token-cache.ts. Kinds: WAITS_ON_OWNER, NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/auth/zai-business-token-cache.ts` (125 lines). Not yet ported.
    Not ported by decision: the business token cache of the Z.ai account service (no account
    code and no connection to that service in this project).

### crates/zc-adapters/src/exec/bash_resource_telemetry.rs

7 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts. Kinds: NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/exec/bash-resource-telemetry.ts` (98 lines):
    CPU and memory samples of a Bash command's process group for the `onToolExecResource`
    telemetry callback.
    
    NOT PORTED, by design: the port has no telemetry (docs/PORTING.md section 7), and the
    adapter option that would receive the samples (`onToolExecResource`) is not part of
    `NodeExecutionAdapterOptions`.

### crates/zc-adapters/src/exec/windows_executable.rs

6 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts. Kinds: OTHER_SYSTEM.

    Port of `apps/zcode-cli/packages/adapters/src/exec/windows-executable.ts` (51 lines): the
    `PATH` and `PATHEXT` candidates of a Windows executable name.
    
    NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix
    only), and its only callers are the Windows branches of `execution_command` and
    `bash_shell_provider`, which are not ported either (their module texts name them).

### crates/zc-adapters/src/mcp/official_auth.rs

3 lines, ledger class PORT, original apps/zcode-cli/packages/adapters/src/mcp/official-auth.ts. Kinds: WAITS_ON_OWNER, NOT_PORTED.

    Port of `apps/zcode-cli/packages/adapters/src/mcp/official-auth.ts` (563 lines). Not yet ported.
    Not ported by decision: the whole file injects Z.ai account identity headers into the
    official MCP servers of that account service (no account code in this project).

### crates/zc-bootstrap/src/zcode_protocol/permission_options.rs

8 lines, ledger class PORT, original apps/zcode-cli/packages/bootstrap/src/zcode-protocol/permission-options.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/bootstrap/src/zcode-protocol/permission-options.ts` (8
    lines): the permission options under the old protocol's name.

### crates/zc-cli/src/command_center/slash_command_help.rs

7 lines, ledger class PORT, original apps/zcode-cli/packages/cli/src/command-center/slash-command-help.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/cli/src/command-center/slash-command-help.ts` (4 lines): the
    help entries of the built-in slash commands under the command center's names.

### crates/zc-contracts/src/path/index.rs

6 lines, ledger class PORT, original apps/zcode-cli/packages/contracts/src/path/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/contracts/src/path/index.ts`: the barrel of the path helpers.

### crates/zc-core/src/hooks/workspace_hook_trust_domain.rs

7 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-domain.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-domain.ts` (4 lines):
    the barrel of the workspace hook trust domain.

### crates/zc-core/src/permission/index.rs

5 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/permission/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/permission/index.ts`: the permission exports
    (`broker.ts`, the deny-all and manual permission brokers, and `service.ts`).

### crates/zc-core/src/runtime/methods/target_completion_verification_telemetry.rs

5 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification-telemetry.ts. Kinds: NOT_PORTED.

    Port of `apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification-telemetry.ts`
    (37 lines): `runTargetCompletionVerificationWithTelemetry` wraps the verification in an agent
    telemetry scope. Not ported (PORTING.md section 7, no telemetry): the caller,
    `target_completion_verification/verify_active_target_completion_for_continuation`, runs the
    verification directly. The file stays for the one to one file map.

### crates/zc-core/src/runtime_task/index.rs

5 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/runtime-task/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/runtime-task/index.ts` (2 lines): the runtime task
    barrel.

### crates/zc-core/src/subagent/runtime_task_registry.rs

4 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/subagent/runtime-task-registry.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/subagent/runtime-task-registry.ts` (1 line): the
    runtime task registry, re-exported under the subagent module.

### crates/zc-core/src/tool/executor/executor.rs

5 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/tool/executor.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/tool/executor.ts` (2 lines): the barrel of the tool
    executor beside the `executor/` directory.

### crates/zc-core/src/tool/handlers/bash_readonly_policy.rs

7 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy.ts`: the barrel
    of the read-only policy.

### crates/zc-core/src/tool/handlers/bash_readonly_policy_flags.rs

7 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags.ts. Kinds: none (no sentence holds a word of the list).

    Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags.ts`: the
    barrel of the safe-flag tables.

### crates/zc-core/src/tool/handlers/guarded/cmd.rs

6 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/tool/handlers/guarded/cmd.ts. Kinds: OTHER_SYSTEM.

    Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/cmd.ts` (117 lines): the
    CMD command reader of the guarded matcher (double quotes and carets, `rd`/`del` targets).
    
    NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix
    only); `guarded/command/match_dangerous_command` answers `Unsupported` for the CMD
    dialect instead of reading the command here.

### crates/zc-core/src/tool/handlers/guarded/windows_delete.rs

6 lines, ledger class PORT, original apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts. Kinds: OTHER_SYSTEM.

    Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/windows-delete.ts` (67
    lines): CMD's `rd /S` and `del` and `robocopy /MIR` or `/PURGE` for the guarded matcher.
    
    NOT PORTED: Windows is out of scope for the port's child processes (`zc_rt/child` is Unix
    only); `guarded/command/match_dangerous_command` answers `Unsupported` for the CMD dialect
    and for `robocopy` under Git Bash.

### crates/zc-cua/src/host_display_contract.rs

8 lines, ledger class PORT, original packages/zcode-cua/host-display-contract.js. Kinds: none (no sentence holds a word of the list).

    Port of `packages/zcode-cua/host-display-contract.js`: how the producer's app associations travel to the
    host's display.

### crates/zc-dwf/src/projections.rs

10 lines, ledger class JS, original apps/zcode-cli/packages/dynamic-workflow/src/projections.ts. Kinds: NOT_PORTED.

    Port of `apps/zcode-cli/packages/dynamic-workflow/src/projections.ts` (110 lines): the
    browser-safe projection barrel `@zcode/dynamic-workflow/projections`.
    
    Not ported, by docs/PORTING.md section 7: every item this barrel re-exports is part of the
    JavaScript workflow analyzer (the `AnalysisCore` types and its JSON codec, the site, causality,
    control-flow, handoff and actor graph projections, their reducers, Mermaid and text
    serializers, the facade `.d.ts` texts and the artifact registry). The analyzer stays
    JavaScript under bun, and no Rust code consumes these projections (the only TypeScript
    consumers are the browser GUI bundles). The journal and run types the Rust host needs live in
    `index.rs`.

### crates/zc-dwf/src/runtime/index.rs

9 lines, ledger class JS, original apps/zcode-cli/packages/dynamic-workflow-runtime/src/index.ts. Kinds: NOT_PORTED.

    Port of `apps/zcode-cli/packages/dynamic-workflow-runtime/src/index.ts` (42 lines): the
    barrel of `@zcode/dynamic-workflow-runtime`, the sandbox harness.
    
    Not ported, by docs/PORTING.md section 7: the barrel re-exports the harness entry
    (`runWorkflowScript`), the child process entry (`childMain`, `renderChildEntry`), the entry
    file writer (`writeChildEntryFile`, `workflowRunsDir`) and the parent/child wire protocol
    types (`ChildMessage`, `ParentMessage`, ...). Both ends of that protocol are JavaScript under
    bun; the Rust host starts the harness as a child process and needs none of these items. The
    journal and run types the host does need live in `crate/index`.

### crates/zc-provider/src/config/index.rs

8 lines, ledger class PORT, original packages/provider/src/config/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/provider/src/config/index.ts`: the public surface of the configuration
    modules.

### crates/zc-shared/src/browser_use/index.rs

8 lines, ledger class PORT, original packages/shared/src/browser-use/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/shared/src/browser-use/index.ts`: the barrel of the browser-use protocol.

### crates/zc-shared/src/gen_ui/index.rs

3 lines, ledger class PORT, original packages/shared/src/gen-ui/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/shared/src/gen-ui/index.ts`: the barrel of the generated UI contract.

### crates/zc-shared/src/mcp_apps/index.rs

10 lines, ledger class PORT, original packages/shared/src/mcp-apps/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/shared/src/mcp-apps/index.ts`: the barrel of MCP Apps.

### crates/zc-shared/src/source_server/index.rs

9 lines, ledger class PORT, original packages/shared/src/source-server/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/shared/src/source-server/index.ts`: the barrel of the source server
    contracts.

### crates/zc-shared/src/web_remote_relay/index.rs

10 lines, ledger class PORT, original packages/shared/src/web-remote-relay/index.ts. Kinds: none (no sentence holds a word of the list).

    Port of `packages/shared/src/web-remote-relay/index.ts`: the public entry of the relay
    module.
    
    The new sources used to be scattered over the legacy root directory, where CI could not
    establish their ownership; the public entry is concentrated in a managed module.
