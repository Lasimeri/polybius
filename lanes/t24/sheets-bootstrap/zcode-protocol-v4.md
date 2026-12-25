# Port sheet: zc-bootstrap zcode-protocol-v4 (the skeletons)

Written by lanes/t24/tools/queue_rest.c (sections (a) to (e) by the code of sheets5.c); paths of the original are relative to its root. Module verdicts: lanes/t24/tools/replacements-map.tsv, by NAMES (run 4); UNASSIGNED = not judged.

- Skeleton files: 53, lines: 22896; READY: 22 files, 3587 lines.
- Skeletons outside this directory that its files wait on: 3 (apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts, apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts, apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts).
- Modules NONE FOUND or PARTLY that they wait on: 2 (node:buffer, node:crypto).

## Queue order (PORT-QUEUE-REST.tsv: ledger layer, importers, path)

1. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-fanout-throttle.ts (layer 0, READY)
2. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts (layer 14, READY)
3. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts (layer 15, READY)
4. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts (layer 15, READY)
5. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts (layer 15, READY)
6. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts (layer 15, READY)
7. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts (layer 15, READY)
8. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/attachment-upload-registry.ts (layer 15, waits)
9. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-workflow-run-deltas.ts (layer 15, READY)
10. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts (layer 15, READY)
11. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-projection.ts (layer 15, READY)
12. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher.ts (layer 16, waits)
13. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/workspace-config-publisher.ts (layer 16, waits)
14. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher-registry.ts (layer 17, waits)
15. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts (layer 20, READY)
16. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/assistant-feedback-persistence.ts (layer 20, READY)
17. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-file-change-summaries.ts (layer 20, READY)
18. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-session-resume.ts (layer 20, READY)
19. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/create-session-command-fact.ts (layer 20, waits)
20. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-permission-observation.ts (layer 20, READY)
21. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts (layer 20, READY)
22. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/highspeed-metrics-persistence.ts (layer 20, READY)
23. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-facts.ts (layer 20, waits)
24. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts (layer 20, READY)
25. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts (layer 20, READY)
26. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/queue-auto-drain.ts (layer 20, READY)
27. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts (layer 21, waits)
28. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-topic-publisher.ts (layer 22, waits)
29. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts (layer 22, waits)
30. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-event-merge.ts (layer 23, waits)
31. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts (layer 54, waits)
32. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts (layer 54, READY)
33. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts (layer 54, READY)
34. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts (layer 55, waits)
35. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts (layer 55, waits)
36. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/stable-fork-target.ts (layer 55, waits)
37. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts (layer 56, waits)
38. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts (layer 57, waits)
39. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts (layer 57, waits)
40. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/model-config.ts (layer 58, waits)
41. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts (layer 59, waits) (circle scc 1433: ported as one step)
42. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts (layer 59, waits) (circle scc 1433: ported as one step)
43. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts (layer 59, waits) (circle scc 1433: ported as one step)
44. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts (layer 59, waits) (circle scc 1433: ported as one step)
45. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts (layer 59, waits) (circle scc 1433: ported as one step)
46. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts (layer 59, waits) (circle scc 1433: ported as one step)
47. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/assistant-feedback.ts (layer 59, waits) (circle scc 1433: ported as one step)
48. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/canonical-intent-replay.ts (layer 59, waits) (circle scc 1433: ported as one step)
49. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/file-rewind.ts (layer 59, waits) (circle scc 1433: ported as one step)
50. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/highspeed-metrics.ts (layer 59, waits) (circle scc 1433: ported as one step)
51. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/index.ts (layer 59, waits) (circle scc 1433: ported as one step)
52. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/selection-side-session.ts (layer 59, waits) (circle scc 1433: ported as one step)
53. apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-mgmt.ts (layer 59, waits) (circle scc 1433: ported as one step)

## The files, each after the files of this directory that it imports

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-fanout-throttle.ts

(a) 113 lines; ledger id 1719; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_fanout_throttle.rs (skeleton)

(b) exports (kind name line):
- constant WORKFLOW_PROGRESS_INDEX_FANOUT_MS 9
- type FanoutTimerHandle 12
- interface SessionsIndexFanoutThrottleOptions 14
- class SessionsIndexFanoutThrottle 45; public methods: clear, clearSession, constructor, notePublished, request

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts

(a) 385 lines; ledger id 1404; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs (skeleton)

(b) exports (kind name line):
- type V4InteractionAnswer 20
- constant ASK_USER_QUESTION_HIDDEN_GRACE_MS 30
- constant ASK_USER_QUESTION_AUTO_RESOLUTION_MS 31
- interface V4InteractionRegistryOptions 32
- function resolveV4InteractionRegistryOptionsFromEnv 38
- type V4InteractionAutoResolution 54
- interface V4InteractionRegistrationOptions 67
- class V4InteractionRegistry 90; public methods: constructor, has, hasPendingForSession, initializeAskUserQuestionAutoResolutionEnabled, register, resolve, resolveFullAccess, setAskUserQuestionAutoResolutionEnabled, snoozeAutoResolution

(c) leans on:
- packages/shared/src/app-runtime-preferences.ts -> crates/zc-shared/src/app_runtime_preferences.rs [ported]: ASK_USER_QUESTION_E2E_CLOCK_SCALE_ENV

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/guarded-interaction-lifecycle.test.ts, 287, 7
- apps/zcode-cli/packages/bootstrap/tests/permission-full-access-broker.test.ts, 191, 7
- apps/zcode-cli/packages/bootstrap/tests/permission-full-access-registry.test.ts, 40, 2
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117

(e) what it does to the world (calls):
- timers 3: queueMicrotask 1, setTimeout 2
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts

(a) 13 lines; ledger id 1723; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/topic_frame_reservation.rs (skeleton)

(b) exports (kind name line):
- interface TopicFrameReservation 4

(c) leans on:
- packages/shared/src/zcode-protocol-v4/wire.ts -> crates/zc-shared/src/zcode_protocol_v4/wire.rs [ported]: type TopicFrameDeliveryKind

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-physical-delivery.test.ts, 61, 1

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts

(a) 509 lines; ledger id 1621; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/command_inbox.rs (skeleton)

(b) exports (kind name line):
- type GuardDecision 17
- interface CommandInboxHost 25
- type CommandInboxOutcome 61
- function queueItemIdForCommand 78
- class CommandInbox 110; public methods: clearSession, constructor, handle, hasPinnedSessionState, pinLiveInput, query, releaseLiveInput

(c) leans on:
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: COMMANDS_REQUIRING_BASE_REVISION, ROW_TARGETING_COMMANDS, parseCommandEnvelope, type CommandAck, type CommandEnvelope, type CommandKey
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol-v4/input-intent.ts -> crates/zc-shared/src/zcode_protocol_v4/input_intent.rs [ported]: type ConversationInputIntent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/command-inbox.test.ts, 649, 25
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts

(a) 225 lines; ledger id 1627; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/projection_state.rs (skeleton)

(b) exports (kind name line):
- constant HYDRATION_TRACE_ID 20
- function createInitialConversationSnapshot 22
- interface AvailabilityContext 106
- function computeAvailability 117
- function computeInputRouting 157
- function deltaBumpsRevision 204

(c) leans on:
- packages/shared/src/zcode-protocol-v4/delta.ts -> crates/zc-shared/src/zcode_protocol_v4/delta.rs [ported]: type ConversationDelta, type StatePatch
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ActionAvailability, type ConversationSnapshot, type GoalState, type InputRouting, type SessionActionAvailability, type SessionControl

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/catalog-cases.test.ts, 699, 29
- apps/zcode-cli/packages/bootstrap/tests/formal-proof-consistency.test.ts, 393, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts

(a) 151 lines; ledger id 1589; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/mcp_elicitation.rs (skeleton)

(b) exports (kind name line):
- constant MCP_ELICITATION_TOOL_NAME 10
- constant MCP_ELICITATION_INTERACTION 11
- constant MCP_ELICITATION_FREE_TEXT_OPTION 13
- interface McpElicitationSchemaField 15
- function readMcpElicitationFields 30
- function mcpElicitationQuestions 67
- function mcpElicitationContentFromAnswers 121

(c) leans on:
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type UserInputQuestionPayload

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts

(a) 101 lines; ledger id 1620; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/persistent_command_index.rs (skeleton)

(b) exports (kind name line):
- type PersistentCommandFactSource 5
- interface PersistentCommandIndexSeed 7
- interface PersistentCommandIndexTarget 13
- interface PersistentCommandIndexHost 18
- class PersistentCommandIndex 40; public methods: constructor, invalidate, lookup, record

(c) leans on:
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandAck, type CommandKey

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/persistent-command-index.test.ts, 91, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/attachment-upload-registry.ts

(a) 287 lines; ledger id 1716; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/attachment_upload_registry.rs (skeleton)

(b) exports (kind name line):
- interface AttachmentUploadRegistryOptions 42
- class AttachmentUploadRegistry 88; public methods: abort, begin, chunk, clear, clearConnection, clearSession, commit, constructor, pruneExpired

(c) leans on:
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type V4AttachmentBeginParams, type V4AttachmentBeginResult, type V4AttachmentChunkParams, type V4AttachmentChunkResult, type V4AttachmentCommitParams, type V4AttachmentCommitResult
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/attachment-upload-registry.test.ts, 187, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-workflow-run-deltas.ts

(a) 98 lines; ledger id 1773; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/conversation_workflow_run_deltas.rs (skeleton)

(b) exports (kind name line):
- function encodeConversationDeltasForLegacy 37
- function workflowRunDeltaGrowthUpperBound 91

(c) leans on:
- packages/shared/src/zcode-protocol-v4/delta.ts -> crates/zc-shared/src/zcode_protocol_v4/delta.rs [ported]: type ConversationDelta
- packages/shared/src/zcode-protocol-v4/wire-codec.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_codec.rs [ported]: utf8JsonByteLength
- packages/shared/src/zcode-protocol-v4/workflow-runs-legacy.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs_legacy.rs [ported]: clampWorkflowRunsForLegacy
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: type WorkflowRunsState

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/conversation-workflow-run-deltas.test.ts, 275, 9

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts

(a) 102 lines; ledger id 1740; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/cua_app_snapshot.rs (skeleton)

(b) exports (kind name line):
- function readOfficialCuaAction 8
- function readCuaInputPid 24
- function readCuaInputBundleId 34
- function resolveCuaAppIdentity 44
- function parseListAppsSnapshot 77

(c) leans on:
- packages/shared/src/zcode-protocol-v4/rows.ts -> crates/zc-shared/src/zcode_protocol_v4/rows.rs [ported]: type CuaAppIdentity

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-projection.ts

(a) 233 lines; ledger id 1774; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_projection.rs (skeleton)

(b) exports (kind name line):
- interface SessionSummaryDeriveExtra 14
- function deriveSessionSummary 25
- class SessionsIndexProjection 135; public methods: constructor, getSnapshot, has, insertSeedIfMissing, remove, seed, upsertFromConversation

(c) leans on:
- packages/shared/src/zcode-protocol-v4/sessions-index-workflow-activity.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index_workflow_activity.rs [ported]: deriveSessionWorkflowActivity
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: type SessionSummary, type SessionsIndexDelta, type SessionsIndexSnapshot
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/sessions-index-projection.test.ts, 584, 17

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher.ts

(a) 375 lines; ledger id 1720; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_publisher.rs (skeleton)

(b) exports (kind name line):
- interface SessionsIndexSubscribeResult 28
- class SessionsIndexPublisher 41; public methods: connectionIdForSubscription, constructor, flush, hasSubscribers, hasSubscription, ingestConversation, mergeMissingStoredSummaries, removeSession, reserveFlush, resyncReserved, seed, seq, subscribe, subscribeReserved, subscriptionIds, unsubscribe

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_projection.rs [skeleton]: SessionsIndexProjection, type SessionSummaryDeriveExtra
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/topic_frame_reservation.rs [skeleton]: type TopicFrameReservation
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: sessionsIndexTopic, type SessionsIndexDelta
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type SessionsIndexTopicFrame
- packages/shared/src/zcode-protocol-v4/wire.ts -> crates/zc-shared/src/zcode_protocol_v4/wire.rs [ported]: type TopicFrameDeliveryKind

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/sessions-index-projection.test.ts, 584, 17
- apps/zcode-cli/packages/bootstrap/tests/topic-publisher-reservation.test.ts, 148, 7

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/workspace-config-publisher.ts

(a) 363 lines; ledger id 1722; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/workspace_config_publisher.rs (skeleton)

(b) exports (kind name line):
- interface WorkspaceConfigSubscribeResult 23
- class WorkspaceConfigPublisher 41; public methods: connectionIdForSubscription, constructor, flush, getState, hasSubscribers, hasSubscription, publish, reserveFlush, resyncReserved, seq, subscribe, subscribeReserved, subscriptionIds, unsubscribe

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/topic_frame_reservation.rs [skeleton]: type TopicFrameReservation
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type WorkspaceConfigTopicFrame
- packages/shared/src/zcode-protocol-v4/wire.ts -> crates/zc-shared/src/zcode_protocol_v4/wire.rs [ported]: type TopicFrameDeliveryKind
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: type WorkspaceConfigDelta, type WorkspaceConfigState, workspaceConfigTopic

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/topic-publisher-reservation.test.ts, 148, 7

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher-registry.ts

(a) 66 lines; ledger id 1721; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_publisher_registry.rs (skeleton)

(b) exports (kind name line):
- class SessionsIndexPublisherRegistry 9; public methods: dispose, ensureActive, get, keys, runExclusive, set

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_publisher.rs [skeleton]: type SessionsIndexPublisher

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts

(a) 24 lines; ledger id 1591; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/task_list_session_membership.rs (skeleton)

(b) exports (kind name line):
- constant TASK_LIST_SESSION_TYPES 10
- function isTaskListSessionType 20

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionTaskType

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/task-list-session-membership.test.ts, 25, 2

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/assistant-feedback-persistence.ts

(a) 83 lines; ledger id 1624; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/assistant_feedback_persistence.rs (skeleton)

(b) exports (kind name line):
- interface PersistAssistantFeedbackInput 11
- function persistAssistantFeedback 25

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type SessionEventStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId, type SessionId, type TraceId

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/assistant-feedback-persistence.test.ts, 127, 2

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-file-change-summaries.ts

(a) 305 lines; ledger id 1615; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/cold_file_change_summaries.rs (skeleton)

(b) exports (kind name line):
- function readConversationFileChangesFromEvents 192
- function buildColdFileChangeSummaries 215

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type TurnFileChangeSummary
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type TurnId
- apps/zcode-cli/packages/contracts/src/rewind/index.ts -> crates/zc-contracts/src/rewind/index.rs [ported]: RewindScope, parseCheckpointCreatedPayload, parseWorkspaceCheckpointArtifact
- apps/zcode-cli/packages/contracts/src/tools/write.ts -> crates/zc-contracts/src/tools/write.rs [ported]: type DiffHunk
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type V4ConversationFileChangesResult
- outside diff [UNASSIGNED]: StructuredPatch, applyPatch, structuredPatch

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/cold-event-merge.test.ts, 1447, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-session-resume.ts

(a) 138 lines; ledger id 1717; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/cold_session_resume.rs (skeleton)

(b) exports (kind name line):
- type ColdSessionResumeOutcome 15
- interface ColdSessionResumeHost 24
- class V4SubscribeSessionUnavailableError 37; public methods: constructor
- class ColdSessionResumeCoordinator 49; public methods: clear, constructor, ensureResumed

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessageWithParts
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-cold-resume.test.ts, 3397, 47

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/create-session-command-fact.ts

(a) 59 lines; ledger id 1617; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/create_session_command_fact.rs (skeleton)

(b) exports (kind name line):
- function lookupGlobalCreateSessionCommand 9

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/command_inbox.rs [skeleton]: queueItemIdForCommand
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandAck

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/create-session-command-fact.test.ts, 67, 3

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-permission-observation.ts

(a) 54 lines; ledger id 1724; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/cua_permission_observation.rs (skeleton)

(b) exports (kind name line):
- class CuaPermissionObservationNormalizer 17; public methods: normalize

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type ToolCallResultPayload
- packages/shared/src/zcode-protocol-v4/cuaPermission.ts -> crates/zc-shared/src/zcode_protocol_v4/cua_permission.rs [ported]: cuaPermissionObservationSchema, cuaRequestAccessStatusSchema, requiredCuaPermissionsForRequestAccessStatus, type CuaPermissionObservation

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts

(a) 451 lines; ledger id 1741; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/event_normalizer.rs (skeleton)

(b) exports (kind name line):
- type CanonicalConversationVisibility 15
- type CanonicalConversationOrigin 16
- interface CanonicalConversationPlacement 26
- interface ConversationNormalizationDiagnostic 31
- interface CanonicalUserIntentFact 50
- interface CanonicalTurnAttachment 105
- interface CanonicalModelStream 109
- interface CanonicalAssistantSegmentFact 121
- interface CanonicalPassthroughFact 128
- type CanonicalConversationFact 133
- interface NormalizeConversationEventContext 138
- interface CanonicalOpenSegmentIdentity 143
- function normalizeConversationEvent 155

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type BackgroundResultOriginMeta, type ModelStreamingPayload, type SessionEvent, type TurnAttachmentMeta, type TurnStartedPayload, type WorkflowLaunchMeta
- apps/zcode-cli/packages/contracts/src/index.ts -> crates/zc-contracts/src/index.rs [ported]: (whole module)
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SyntheticUserMessageSource
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type HighspeedMessageMetadata, type TurnInputIntentMetadata
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/event-normalizer.test.ts, 271, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/highspeed-metrics-persistence.ts

(a) 189 lines; ledger id 1625; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/highspeed_metrics_persistence.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- interface PersistHighspeedMetricsInput 13
- interface PersistHighspeedTimingInput 35
- function persistHighspeedTiming 64
- function persistHighspeedMetrics 133

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type HighspeedMessageMetadata, type SessionEventStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createEventId, type SessionId, type TraceId
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: highspeedMessageMetaSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/highspeed-metrics-persistence.test.ts, 184, 3

(e) what it does to the world (calls):
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-facts.ts

(a) 155 lines; ledger id 1626; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/persistent_command_facts.rs (skeleton)

(b) exports (kind name line):
- constant V4_COMMAND_FACT_SESSION_ENTRY 10
- function loadPersistentCommandFacts 34
- function savePersistentCommandFact 139

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/persistent_command_index.rs [skeleton]: type PersistentCommandFactSource
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessageWithParts, type SessionInputRecord, type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandAck

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/persistent-command-facts.test.ts, 245, 3
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts

(a) 54 lines; ledger id 1738; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/product_projection_bash_progress.rs (skeleton)

(b) exports (kind name line):
- function projectToolActivity 14
- function clearSettledOutputPreviews 42

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type ToolCallProgressPayload, type ToolCallStartedPayload
- packages/shared/src/execution-output-preview.ts -> crates/zc-shared/src/execution_output_preview.rs [ported]: executionOutputPreviewSchema
- packages/shared/src/zcode-protocol-v4/delta.ts -> crates/zc-shared/src/zcode_protocol_v4/delta.rs [ported]: type ConversationDelta
- packages/shared/src/zcode-protocol-v4/rows.ts -> crates/zc-shared/src/zcode_protocol_v4/rows.rs [ported]: type ToolCallRow

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts

(a) 190 lines; ledger id 1742; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/projection_rows.rs (skeleton)

(b) exports (kind name line):
- interface RowBaseInput 21
- function mapTurnHeaderOrigin 29
- function mapUserInputOrigin 45
- function buildTurnHeaderRow 66
- function buildUserInputRow 78
- function mapTurnResultToHeaderState 114
- function mapCompactMarkerStatus 129
- function mapCompactMarkerOrigin 149
- function mapGoalStatus 158
- function buildToolOutput 171

(c) leans on:
- apps/zcode-cli/packages/contracts/src/compact/index.ts -> crates/zc-contracts/src/compact/index.rs [ported]: type CompactTimelineStatus, type CompactTrigger
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type ToolResultPayload, type TurnResultType, type TurnStartedPayload
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SyntheticUserMessageSource
- apps/zcode-cli/packages/contracts/src/tools/target.ts -> crates/zc-contracts/src/tools/target.rs [ported]: type GoalStatus
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS
- packages/shared/src/zcode-protocol-v4/rows.ts -> crates/zc-shared/src/zcode_protocol_v4/rows.rs [ported]: type TimelineMarkerPayload, type TurnHeaderRow, type UserInputRow
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type GoalState
- packages/shared/src/zcode-protocol-v4/toolDisplay.ts -> crates/zc-shared/src/zcode_protocol_v4/tool_display.rs [ported]: type ToolOutput

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/conversation-material-projection.test.ts, 18, 1

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/queue-auto-drain.ts

(a) 19 lines; ledger id 1623; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/queue_auto_drain.rs (skeleton)

(b) exports (kind name line):
- function shouldAutoDrainV4QueueHead 7

(c) leans on:
- apps/zcode-cli/packages/contracts/src/tools/target.ts -> crates/zc-contracts/src/tools/target.rs [ported]: type GoalStatus

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts

(a) 5918 lines; ledger id 1619; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs (skeleton)

(b) exports (kind name line):
- interface SessionConfigSeed 244
- interface SessionUsageSeed 255
- interface SessionSubagentsSeed 268
- interface StableForkCandidate 274
- type StableForkCandidateResolution 303
- interface ConversationEditTarget 314
- type ConversationRowTargetAction 341
- type ConversationRowTargetResolution 351
- class ProductProjection 434; public methods: applyEvent, applyEventAtomically, applyHydrationEvent, beginHydrationReplay, completeHydrationReplay, constructor, establishedStreamingAppend, getDroppedContentStreamEventCount, getEntityIdForRow, getMessageIdForRow, getMessageIdsForTurnRow, getNormalizationDiagnostics, getSnapshot, getTurnIdForRow, getTurnRewindAnchor, isLatestAssistantSegmentRow, isLatestEditableUserRow, isLatestRetryAssistantRow, resolveEditTarget, resolveEditTargetByEntityId, resolveRowActionTarget, resolveStableForkCandidate, seedConfig, seedSharedContextImport, seedSubagents, seedUsage, setRuntimeInitialization

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/permission-options.ts -> crates/zc-bootstrap/src/permission_options.rs [ported]: SESSION_ALLOW_PERMISSION_OPTION_KIND, buildProtocolPermissionOptions
- apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts -> crates/zc-bootstrap/src/tool_call_product_visibility.rs [skeleton]: shouldHideInvalidToolCallFromProduct
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/cua_app_snapshot.rs [skeleton]: parseListAppsSnapshot, readOfficialCuaAction, resolveCuaAppIdentity
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/event_normalizer.rs [skeleton]: normalizeConversationEvent, type CanonicalAssistantSegmentFact, type CanonicalConversationFact, type CanonicalModelStream, type CanonicalOpenSegmentIdentity, type CanonicalUserIntentFact, type ConversationNormalizationDiagnostic
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/mcp_elicitation.rs [skeleton]: MCP_ELICITATION_INTERACTION, MCP_ELICITATION_TOOL_NAME, mcpElicitationQuestions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection_bash_progress.rs [skeleton]: clearSettledOutputPreviews, projectToolActivity
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/projection_rows.rs [skeleton]: buildToolOutput, buildTurnHeaderRow, mapCompactMarkerOrigin, mapCompactMarkerStatus, mapGoalStatus, mapTurnResultToHeaderState
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/projection_state.rs [skeleton]: HYDRATION_TRACE_ID, computeAvailability, computeInputRouting, createInitialConversationSnapshot, deltaBumpsRevision
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type AssistantFeedbackUpdatedPayload, type CompactLifecyclePayload, type DynamicWorkflowRunProgressPayload, type HighspeedMetricsUpdatedPayload, type ModelCompletePayload, type ModelNetworkStatusPayload, type ModelSelectedPayload, type ModelStreamingPayload, type PermissionDeniedPayload, type PermissionRequestedPayload, type PermissionResolvedPayload, type PluginUiAppToolCallRequestedPayload, type PluginUiResourceListChangedPayload, type PluginUiResourceUpdatedPayload, type SessionEvent, type SessionForkedPayload, type SessionInputPromotedPayload, type TargetChangedPayload, type TargetCompletionVerificationPayload, type ToolCallErrorPayload, type ToolCallProgressPayload, type ToolCallResultPayload, type ToolCallScheduledPayload, type ToolCallStartedPayload, type TurnCompletePayload, type TurnErrorPayload, type TurnExecutionModelFallbackPayload, type TurnSteerDeliveryChangedPayload, type TurnSteerDiscardedPayload, type TurnSteerDispatchChangedPayload, type TurnSteerDrainedPayload, type TurnSteerQueuedPayload, type UserInputAutoResolutionUpdatedPayload, type WorkspaceHookAdmissionUpdatedPayload, type WorkspaceHookReviewRequestedPayload, type WorkspaceHookReviewSettledPayload, type WorkspaceHookReviewSupersededPayload
- apps/zcode-cli/packages/contracts/src/events/stream-recovery.events.ts -> crates/zc-contracts/src/events/stream_recovery_events.rs [ported]: type StreamRecoveryRetryStartedPayload, type StreamRecoveryStartedPayload, type StreamingToolLedgerPayload
- apps/zcode-cli/packages/contracts/src/hooks/index.ts -> crates/zc-contracts/src/hooks/index.rs [ported]: type HookRunLifecyclePayload
- apps/zcode-cli/packages/contracts/src/index.ts -> crates/zc-contracts/src/index.rs [ported]: (whole module)
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type TurnInputIntentMetadata
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: getModelUsageContextTokens, type ModelUsage
- apps/zcode-cli/packages/contracts/src/tools/amend-workflow.ts -> crates/zc-contracts/src/tools/amend_workflow.rs [ported]: AMEND_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/create-workflow.ts -> crates/zc-contracts/src/tools/create_workflow.rs [ported]: CREATE_WORKFLOW_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/deferred-tool-call.ts -> crates/zc-contracts/src/tools/deferred_tool_call.rs [ported]: DEFERRED_TOOL_CALL_NAME
- apps/zcode-cli/packages/contracts/src/tools/tool-result-metadata.ts -> crates/zc-contracts/src/tools/tool_result_metadata.rs [ported]: type ToolResultDisplayPayload
- packages/shared/src/background-task-controls.ts -> crates/zc-shared/src/background_task_controls.rs [ported]: resolveZCodeBackgroundTaskControlKind
- packages/shared/src/background-task-notifications.ts -> crates/zc-shared/src/background_task_notifications.rs [ported]: parseZCodeBackgroundTaskNotificationText, zcodeBackgroundTaskNotificationToolUpdateStatus
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/streaming-tool-input-preview.ts -> crates/zc-shared/src/streaming_tool_input_preview.rs [ported]: ZCODE_FILE_STREAMING_TOOL_INPUT_PREVIEW_MIN_INTERVAL_MS, isZCodeFileStreamingToolInputPreviewTool
- packages/shared/src/tool-plan-adapter.ts -> crates/zc-shared/src/tool_plan_adapter.rs [ported]: extractPlanStepsFromToolInput, extractPlanStepsFromToolOutput
- packages/shared/src/workspace-hook-review-monotonicity.ts -> crates/zc-shared/src/workspace_hook_review_monotonicity.rs [ported]: verdictWorkspaceHookReviewRequest
- packages/shared/src/zcode-api-retry-status.ts -> crates/zc-shared/src/zcode_api_retry_status.rs [ported]: isZCodeModelRetryRecoveryProgressPayload
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: WORKFLOW_REFINE_PERMISSION_OPTION_ID
- packages/shared/src/zcode-protocol-v4/apply.ts -> crates/zc-shared/src/zcode_protocol_v4/apply.rs [ported]: applyConversationDeltas, applyConversationDeltasMutable, createMutableConversationSnapshotAccumulator, type MutableConversationSnapshotAccumulator
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: PROTOCOL_V4_LIMITS, type ConversationRowTarget
- packages/shared/src/zcode-protocol-v4/delta.ts -> crates/zc-shared/src/zcode_protocol_v4/delta.rs [ported]: type ConversationDelta, type StatePatch
- packages/shared/src/zcode-protocol-v4/rows.ts -> crates/zc-shared/src/zcode_protocol_v4/rows.rs [ported]: type AssistantTextRow, type ConversationRow, type CuaAppIdentity, type HookExecutionProjection, type HookInvocationRow, type ReasoningRow, type SubagentRow, type TimelineMarkerPayload, type TimelineMarkerRow, type ToolCallRow, type TurnHeaderRow, type TurnWorkSegment, type UserInputRow
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: PERMISSION_FULL_ACCESS_OPTION_ID, type ApiRetryState, type BackgroundWorkSummary, type ConversationSnapshot, type GoalState, type PendingInteraction, type QueueItem, type RunningSubagentSummary, type SessionControl, type SessionUsageState, type SubagentProjectionState, type UserInputQuestionPayload
- packages/shared/src/zcode-protocol-v4/toolDisplay.ts -> crates/zc-shared/src/zcode_protocol_v4/tool_display.rs [ported]: type ToolCallDisplay
- packages/shared/src/zcode-protocol-v4/workflow-runs-delta.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs_delta.rs [ported]: diffWorkflowRunsState
- packages/shared/src/zcode-protocol-v4/workflow-runs-reducer.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs_reducer.rs [ported]: reduceWorkflowRunsState, type WorkflowRunProgressEnvelope
- packages/shared/src/zcode-protocol-v4/workspace-hook-review.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_hook_review.rs [ported]: workspaceHookReviewRequestPayloadSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/catalog-cases.test.ts, 699, 29
- apps/zcode-cli/packages/bootstrap/tests/cold-event-merge.test.ts, 1447, 19
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher-workflow-runs.test.ts, 453, 13
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher.test.ts, 1782, 41
- apps/zcode-cli/packages/bootstrap/tests/deferred-call-product-projection.test.ts, 246, 4
- apps/zcode-cli/packages/bootstrap/tests/deferred-call-stream-recovery-projection.test.ts, 193, 1
- apps/zcode-cli/packages/bootstrap/tests/formal-proof-consistency.test.ts, 393, 8
- apps/zcode-cli/packages/bootstrap/tests/guarded-interaction-lifecycle.test.ts, 287, 7
- apps/zcode-cli/packages/bootstrap/tests/guarded-projection.test.ts, 64, 1
- apps/zcode-cli/packages/bootstrap/tests/permission-full-access-projection.test.ts, 123, 2
- apps/zcode-cli/packages/bootstrap/tests/product-projection-bash-progress.test.ts, 156, 6
- apps/zcode-cli/packages/bootstrap/tests/product-projection-cold-hydration.test.ts, 736, 10
- apps/zcode-cli/packages/bootstrap/tests/product-projection-open-tools.test.ts, 397, 8
- apps/zcode-cli/packages/bootstrap/tests/product-projection-reusable-workflow-gate.test.ts, 290, 8
- apps/zcode-cli/packages/bootstrap/tests/product-projection.test.ts, 10245, 216
- apps/zcode-cli/packages/bootstrap/tests/queue-input-fidelity.test.ts, 81, 2
- apps/zcode-cli/packages/bootstrap/tests/row-identity-materialization.test.ts, 98, 1
- apps/zcode-cli/packages/bootstrap/tests/session-persistence.test.ts, 3011, 38
- apps/zcode-cli/packages/bootstrap/tests/sessions-index-projection.test.ts, 584, 17
- apps/zcode-cli/packages/bootstrap/tests/transcript-hydration.test.ts, 3601, 73
- apps/zcode-cli/packages/bootstrap/tests/v4-cold-resume.test.ts, 3397, 47
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-topic-publisher.ts

(a) 1222 lines; ledger id 1718; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/conversation_topic_publisher.rs (skeleton)

(b) exports (kind name line):
- function coldHydrationJsonByteLength 70
- interface ConversationSubscribeParams 114
- interface ConversationSubscribeResult 126
- interface ConversationResyncRequest 135
- interface ConversationTopicPublisherOptions 140
- interface ConversationSubscriberBufferLimits 151
- class ProjectionPayloadTooLargeError 159; public methods: constructor
- constant PROJECTION_TERMINAL_RESERVE_BYTES 172
- type ConversationSubscriberBufferResult 186
- function conversationSubscriberBufferByteLimit 209
- function appendConversationSubscriberBuffer 224
- class ConversationTopicPublisher 250; public methods: connectionIdForSubscription, constructor, flush, getDroppedContentStreamEventCount, getMessageIdForRow, getMessageIdsForTurnRow, getPlans, getRowsRange, getSnapshot, getTurnIdForRow, getTurnRewindAnchor, getWireSnapshotLogicalBytes, hasSubscribers, hasSubscription, ingest, isLatestAssistantSegmentRow, isLatestEditableUserRow, isLatestRetryAssistantRow, measureInputAdmissionProjectionBytes, rehydrate, reserveFlush, resolveRowActionTarget, resolveStableForkCandidate, resync, resyncReserved, seedConfig, seedSharedContextImport, seedSubagents, seedUsage, setRuntimeInitialization, subscribe, subscribeReserved, unsubscribe

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-workflow-run-deltas.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/conversation_workflow_run_deltas.rs [skeleton]: encodeConversationDeltasForLegacy, workflowRunDeltaGrowthUpperBound
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: ProductProjection, type ConversationRowTargetAction, type ConversationRowTargetResolution, type SessionConfigSeed, type SessionSubagentsSeed, type SessionUsageSeed, type StableForkCandidateResolution
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/topic_frame_reservation.rs [skeleton]: type TopicFrameReservation
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- packages/shared/src/zcode-protocol-v4/coalesce.ts -> crates/zc-shared/src/zcode_protocol_v4/coalesce.rs [ported]: coalesceConversationDeltas
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: DELIVERY_PROFILES, PROTOCOL_V4_LIMITS, type ConversationRowTarget, type DeliveryProfile, type DeliveryProfileName
- packages/shared/src/zcode-protocol-v4/delta.ts -> crates/zc-shared/src/zcode_protocol_v4/delta.rs [ported]: statePatchSchema, type ConversationDelta
- packages/shared/src/zcode-protocol-v4/profiles.ts -> crates/zc-shared/src/zcode_protocol_v4/profiles.rs [ported]: filterConversationDeltasForProfile, filterConversationRowsForProfile
- packages/shared/src/zcode-protocol-v4/rows.ts -> crates/zc-shared/src/zcode_protocol_v4/rows.rs [ported]: type ToolCallRow
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot, type QueueItem
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: type ConversationTopicFrame, type SubscribeAck, type V4ConversationPlansResult, type V4ConversationRowsRangeResult
- packages/shared/src/zcode-protocol-v4/wire-codec.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_codec.rs [ported]: utf8JsonByteLength
- packages/shared/src/zcode-protocol-v4/wire.ts -> crates/zc-shared/src/zcode_protocol_v4/wire.rs [ported]: type TopicFrameDeliveryKind
- packages/shared/src/zcode-protocol-v4/workflow-runs-legacy.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs_legacy.rs [ported]: clampWorkflowRunsForLegacy
- outside node:buffer [PARTLY crates/zc-libs/src/codec.rs]: Buffer

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/compacted-full-history-cold-hydration.perf.test.ts, 403, 1
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher-hydration-bound.test.ts, 375, 6
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher-workflow-run-eviction.test.ts, 375, 8
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher-workflow-runs.test.ts, 453, 13
- apps/zcode-cli/packages/bootstrap/tests/conversation-topic-publisher.test.ts, 1782, 41
- apps/zcode-cli/packages/bootstrap/tests/deferred-call-product-projection.test.ts, 246, 4
- apps/zcode-cli/packages/bootstrap/tests/deferred-call-stream-recovery-projection.test.ts, 193, 1
- apps/zcode-cli/packages/bootstrap/tests/topic-publisher-reservation.test.ts, 148, 7
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts

(a) 2196 lines; ledger id 1737; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/transcript_hydration.rs (skeleton)

(b) exports (kind name line):
- interface HydratedGoalVerificationEntry 995
- function goalVerificationEntriesFromSessionEntries 1010
- function synthesizeEventsFromMessages 1594
- function eventsCoverTranscript 2173

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts -> crates/zc-bootstrap/src/tool_call_product_visibility.rs [skeleton]: shouldHideInvalidToolCallFromProduct
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: ProductProjection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/projection_state.rs [skeleton]: HYDRATION_TRACE_ID
- apps/zcode-cli/packages/contracts/src/compact/index.ts -> crates/zc-contracts/src/compact/index.rs [ported]: CompactTimelineStatus, CompactTrigger, type CompactTimelineStatus
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type BackgroundResultOriginMeta, type SessionEvent, type TurnFileChangeSummary
- apps/zcode-cli/packages/contracts/src/events/stream-recovery.events.ts -> crates/zc-contracts/src/events/stream_recovery_events.rs [ported]: STREAM_RECOVERY_DISCARDED_ERROR_NAME
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type AssistantErrorInfo, type MessagePart, type MessageWithParts
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type TurnInputIntentMetadata
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createSessionId, type EventId, type SessionId, type TraceId, type TurnId
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: ModelErrorCode
- apps/zcode-cli/packages/contracts/src/tools/tool-result-metadata.ts -> crates/zc-contracts/src/tools/tool_result_metadata.rs [ported]: parseCompletedToolPartMetadata
- packages/shared/src/conversation-message-projection-policy.ts -> crates/zc-shared/src/conversation_message_projection_policy.rs [ported]: getConversationMessageProjectionPolicy, getConversationModelOnlyTurnTriggerSource, isConversationRealUserTurnStarter
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: highspeedMessageMetaSchema, isHighspeedProviderId
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-v4/input-intent.ts -> crates/zc-shared/src/zcode_protocol_v4/input_intent.rs [ported]: conversationInputIntentSchema
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: errorAttributionSchema, type ErrorAttribution
- packages/shared/src/zcode-protocol-v4/workflow-row-meta.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_row_meta.rs [ported]: type WorkflowLaunchMeta, workflowBlockedMetaSchema, workflowLaunchMetaSchema, workflowNotificationMetaSchema

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/cold-event-merge.test.ts, 1447, 19
- apps/zcode-cli/packages/bootstrap/tests/deferred-call-stream-recovery-projection.test.ts, 193, 1
- apps/zcode-cli/packages/bootstrap/tests/session-persistence.test.ts, 3011, 38
- apps/zcode-cli/packages/bootstrap/tests/transcript-hydration.test.ts, 3601, 73

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-event-merge.ts

(a) 919 lines; ledger id 1616; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/cold_event_merge.rs (skeleton)

(b) exports (kind name line):
- interface ConversationMaterializationSource 18
- function loadPersistedConversationMaterialization 56
- interface ColdEventMergeDiagnostic 123
- interface ColdEventMergeResult 135
- function mergeColdConversationEvents 729

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/transcript_hydration.rs [skeleton]: goalVerificationEntriesFromSessionEntries, synthesizeEventsFromMessages, type HydratedGoalVerificationEntry
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type TurnFileChangeSummary
- apps/zcode-cli/packages/contracts/src/index.ts -> crates/zc-contracts/src/index.rs [ported]: (whole module)
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessageWithParts, type SessionEntryInfo
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type TurnId
- apps/zcode-cli/packages/contracts/src/rewind/index.ts -> crates/zc-contracts/src/rewind/index.rs [ported]: selectActiveConversationBranch
- apps/zcode-cli/packages/contracts/src/tools/target.ts -> crates/zc-contracts/src/tools/target.rs [ported]: type SessionGoal
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/cold-event-merge.test.ts, 1447, 19
- apps/zcode-cli/packages/bootstrap/tests/compacted-full-history-cold-hydration.perf.test.ts, 403, 1
- apps/zcode-cli/packages/bootstrap/tests/product-projection-cold-hydration.test.ts, 736, 10

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts

(a) 327 lines; ledger id 1618; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs (skeleton)

(b) exports (kind name line):
- interface V4CommandLogger 35
- type V4QueueItemCommand 40
- type V4TurnExecution 43
- interface V4QueuedTurnExecution 49
- type V4StableForkTargetResolution 54
- interface V4SessionRecordView 66
- interface V4CommandCoreHost 92

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/interaction_registry.rs [skeleton]: type V4InteractionRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: type ConversationEditTarget, type ConversationRowTargetAction, type ConversationRowTargetResolution
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionTaskType, type StableForkGoalBoundaryMetadata
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/dynamic-workflow-feature.ts -> crates/zc-shared/src/dynamic_workflow_feature.rs [ported]: type DynamicWorkflowMode
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandAck, type CommandEnvelope, type CommandPayloadMap
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: type ConversationRowTarget
- packages/shared/src/zcode-protocol-v4/fork.ts -> crates/zc-shared/src/zcode_protocol_v4/fork.rs [ported]: type StableForkTarget, type StableForkTargetResolution
- packages/shared/src/zcode-protocol-v4/input-intent.ts -> crates/zc-shared/src/zcode_protocol_v4/input_intent.rs [ported]: type ConversationInputIntent
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type QueueItem

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/offpeak-prompt-turn-disallowlist.test.ts, 126, 8
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94
- apps/zcode-cli/packages/bootstrap/tests/v4-native-assistant-feedback.test.ts, 59, 2
- apps/zcode-cli/packages/bootstrap/tests/v4-native-attachments.test.ts, 1297, 29
- apps/zcode-cli/packages/bootstrap/tests/v4-native-commands.test.ts, 2091, 58
- apps/zcode-cli/packages/bootstrap/tests/v4-native-fork-edit-retry.test.ts, 1646, 35
- apps/zcode-cli/packages/bootstrap/tests/v4-native-goal-compact.test.ts, 517, 22
- apps/zcode-cli/packages/bootstrap/tests/v4-native-highspeed-metrics.test.ts, 70, 2
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117
- apps/zcode-cli/packages/bootstrap/tests/v4-native-model-config.test.ts, 510, 23
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32
- apps/zcode-cli/packages/bootstrap/tests/v4-native-selection-side-chat.test.ts, 223, 4
- apps/zcode-cli/packages/bootstrap/tests/v4-native-session-mgmt.test.ts, 403, 17
- apps/zcode-cli/packages/bootstrap/tests/v4-retry-reminder-persistence.test.ts, 177, 1

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts

(a) 119 lines; ledger id 1732; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs (skeleton)

(b) exports (kind name line):
- function isUriAttachmentRef 20
- function mapAttachmentRefsToTurnAttachments 112

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp
- apps/zcode-cli/packages/core/src/agent/turn-state.ts -> crates/zc-core/src/agent/turn_state.rs [ported]: type TurnAttachment
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-attachments.test.ts, 1297, 29

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts

(a) 31 lines; ledger id 1601; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/model_config_mutation.rs (skeleton)

(b) exports (kind name line):
- function runSessionModelConfigMutation 13

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeApp

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/model-config-mutation.test.ts, 43, 2

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts

(a) 23 lines; ledger id 1731; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs (skeleton)

(b) exports (kind name line):
- class V4SessionNotFoundError 4; public methods: constructor
- function requireRecord 11

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-model-config.test.ts, 510, 23
- apps/zcode-cli/packages/bootstrap/tests/v4-native-session-mgmt.test.ts, 403, 17

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts

(a) 195 lines; ledger id 1735; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs (skeleton)

(b) exports (kind name line):
- class V4InputAdmissionRejectedError 17; public methods: constructor
- function hasPromptInput 28
- class V4HeldQueueDispositionRequiredError 33; public methods: constructor
- class V4HeldQueueConfirmationStaleError 42; public methods: constructor
- function enqueueDeferredInputForBusyWork 50
- function applyHeldQueueDisposition 88
- function resolveSubmittedExecutionState 121
- function resolveSessionFallbackModelSelection 171
- function resolveOrdinaryQueueModelSelection 180

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/provider-registry-selection.ts -> crates/zc-bootstrap/src/app/provider_registry_selection.rs [ported]: parseProviderQualifiedModelSelection
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type SteerTurnOptions
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView
- apps/zcode-cli/packages/core/src/agent/turn-state.ts -> crates/zc-core/src/agent/turn_state.rs [ported]: type TurnAttachment
- packages/shared/src/execution-state.ts -> crates/zc-shared/src/execution_state.rs [ported]: resolveExecutionState
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-v4/submission.ts -> crates/zc-shared/src/zcode_protocol_v4/submission.rs [ported]: type SubmissionMode

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-commands.test.ts, 2091, 58

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/stable-fork-target.ts

(a) 189 lines; ledger id 1622; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/stable_fork_target.rs (skeleton)

(b) exports (kind name line):
- function resolveStableForkTargetFromTranscript 73

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4StableForkTargetResolution
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: type StableForkCandidate
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION, type MessageWithParts, type SessionStorePort, type StableForkGoalBoundaryMetadata
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type MessageId
- packages/shared/src/conversation-message-projection-policy.ts -> crates/zc-shared/src/conversation_message_projection_policy.rs [ported]: isConversationRealUserTurnStarter
- packages/shared/src/zcode-protocol-v4/fork.ts -> crates/zc-shared/src/zcode_protocol_v4/fork.rs [ported]: type StableForkTarget

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/stable-fork-target.test.ts, 185, 4

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts

(a) 321 lines; ledger id 1614; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/interaction_background.rs (skeleton)

(b) exports (kind name line):
- class V4CapabilityUnsupportedError 27; public methods: constructor
- class V4WorkspaceHookReviewRejectedError 81; public methods: constructor
- constant interactionBackgroundHandlers 310

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: BACKGROUND_WORK_CANCEL_REJECTED_FAULT_PREFIX, type CommandEnvelope, type CommandPayloadMap, type CommandResult
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: PERMISSION_FULL_ACCESS_OPTION_ID
- packages/shared/src/zcode-protocol-v4/workflow-command-rejections.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_command_rejections.rs [ported]: SAVED_WORKFLOW_START_REJECTED_FAULT_PREFIX, WORKFLOW_RUN_RESUME_REJECTED_FAULT_PREFIX, type SavedWorkflowStartRejectionReason
- packages/shared/src/zcode-protocol-v4/workflow-run-settings-command.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_run_settings_command.rs [ported]: WORKFLOW_RUN_SETTINGS_REJECTED_FAULT_PREFIX, type WorkflowRunSettingsRejectionReason

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts

(a) 371 lines; ledger id 1733; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs (skeleton)

(b) exports (kind name line):
- interface StartPromptTurnParamsBase 14
- type StartPromptTurnParams 35
- interface PromptTurnStartResult 37
- class V4PromptRejectedError 47; public methods: constructor
- function isPromptTurnStartUncertainFailure 60
- function preflightPromptTurn 68
- function startPromptTurn 150
- function startPreflightedPromptTurn 163
- function buildTurnToolDisallowlist 306
- function resolveTurnAutomationId 324
- function resolveTurnOffPeakTaskId 336
- function turnBackgroundAttributionOf 350

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type SendInputOptions, type SendInputResult
- apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts -> crates/zc-bootstrap/src/session_execution/residency_lease.rs [skeleton]: runWithSessionResidencyFinalization
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type TurnBackgroundAttribution
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type TurnInputIntentMetadata
- apps/zcode-cli/packages/core/src/agent/turn-state.ts -> crates/zc-core/src/agent/turn_state.rs [ported]: type TurnAttachment
- packages/shared/src/bots.ts -> crates/zc-shared/src/bots/bots.rs [ported]: type ZCodeAutomationBotDeliveryTarget
- packages/shared/src/off-peak-execution.ts -> crates/zc-shared/src/off_peak_execution.rs [ported]: OFF_PEAK_EXECUTION_TOOL_DENYLIST

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/offpeak-prompt-turn-disallowlist.test.ts, 126, 8
- apps/zcode-cli/packages/bootstrap/tests/v4-native-commands.test.ts, 2091, 58
- apps/zcode-cli/packages/bootstrap/tests/v4-native-selection-side-chat.test.ts, 223, 4

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts

(a) 3429 lines; ledger id 1587; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs (skeleton)

(b) exports (kind name line):
- type V4GatewayErrorContext 193
- interface V4GatewayHost 217
- interface ConversationV4GatewayOptions 463
- constant DETACHED_CHILD_PUBLISHER_GRACE_MS 509
- interface V4SubscribeDispatchResult 532
- function encodeReservedTopicFrame 539
- function emitReservedTopicFrame 553
- class ConversationV4Gateway 596; public methods: assertSessionRuntimeDeactivatable, attachmentAbort, attachmentBegin, attachmentChunk, attachmentCommit, attachmentPreviewSource, attachmentRead, backgroundBashOutput, collectMemoryDiagnostics, constructor, conversationAttachmentRead, conversationAttachmentStat, deactivateSession, dispose, disposeSession, fileChanges, fileRewindPreview, flushNow, getInputRoutingMode, getMessageIdForRow, getMessageIdsForTurnRow, getQueueHead, getQueueItem, getQueueLength, getSessionFollowupMode, getTurnIdForRow, getTurnRewindAnchor, handleCommand, hasConversationSubscribers, hasQueueItemKind, hasQueuedDelivery, hasResidencyBlockingCommands, ingest, ingestDetachedLiveSession, isLatestAssistantSegmentRow, isLatestEditableUserRow, isLatestRetryAssistantRow, plans, pruneDetachedChildPublishers, publishWorkspaceConfig, queryCommands, reconcileSessions, resolveRowActionTarget, resolveStableForkCandidate, resyncReserved, rowsRange, setConnectionFlowState, subscribe, subscribeReserved, subscribeSessionsIndex, subscribeSessionsIndexReserved, subscribeWorkspaceConfig, subscribeWorkspaceConfigReserved, unsubscribe, updateSharedContextImport, waitForPermissionGrantCommit, waitForProjectionEventCommit, workflowRunArtifactData, workflowRunArtifactRead, workflowRunArtifacts, workflowRunEvents, workflowRunNodeResult, workflowRunWorkspace, workflowRuns
- class V4CommandNotImplementedError 3408; public methods: constructor
- class V4CommandNoopError 3421; public methods: constructor

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/attachment-upload-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/attachment_upload_registry.rs [skeleton]: AttachmentUploadRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-session-resume.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/cold_session_resume.rs [skeleton]: ColdSessionResumeCoordinator, V4SubscribeSessionUnavailableError, type ColdSessionResumeOutcome
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/command_inbox.rs [skeleton]: CommandInbox
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/interaction_background.rs [skeleton]: V4CapabilityUnsupportedError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-topic-publisher.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/conversation_topic_publisher.rs [skeleton]: ConversationTopicPublisher, ProjectionPayloadTooLargeError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-permission-observation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/cua_permission_observation.rs [skeleton]: CuaPermissionObservationNormalizer
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: type ConversationRowTargetAction, type SessionConfigSeed, type SessionSubagentsSeed, type SessionUsageSeed
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-fanout-throttle.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_fanout_throttle.rs [skeleton]: SessionsIndexFanoutThrottle
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher-registry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_publisher_registry.rs [skeleton]: SessionsIndexPublisherRegistry
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/sessions_index_publisher.rs [skeleton]: SessionsIndexPublisher
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/topic_frame_reservation.rs [skeleton]: type TopicFrameReservation
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/workspace-config-publisher.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/workspace_config_publisher.rs [skeleton]: WorkspaceConfigPublisher
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type TargetChangedPayload
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-workspace.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_workspace_port.rs [ported]: type DynamicWorkflowRunWorkspaceNode, type DynamicWorkflowRunWorkspaceNodeResult
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunArtifact, type DynamicWorkflowRunArtifactBytes, type DynamicWorkflowRunArtifactItemsResult, type DynamicWorkflowRunEventsResult, type DynamicWorkflowRunSessionSummary
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: isFileSystemPortError, type FileSystemErrorCode
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessageWithParts
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type TurnId
- packages/shared/src/background-bash-output.ts -> crates/zc-shared/src/background_bash_output.rs [ported]: backgroundBashOutputResultSchema, type BackgroundBashOutputResult
- packages/shared/src/markdown-artifact-images.ts -> crates/zc-shared/src/markdown_artifact_images.rs [ported]: extractMarkdownArtifactImageRefs
- packages/shared/src/mcp-apps/schemas.ts -> crates/zc-shared/src/mcp_apps/schemas.rs [ported]: pluginUiToolResultNotificationSchema, type PluginUiToolResultNotification
- packages/shared/src/zcode-protocol-v4/attachment-faults.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_faults.rs [ported]: ZCODE_ATTACHMENT_FAULT_CODES, ZCodeAttachmentFaultError, readZCodeAttachmentFaultCode
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: commandsQueryParamsSchema, commandsQueryResultSchema, isSessionHistoryManagementCommand, parseCommandEnvelope, type CommandAck, type CommandEnvelope, type CommandKey, type CommandResult, type CommandsQueryResult
- packages/shared/src/zcode-protocol-v4/core.ts -> crates/zc-shared/src/zcode_protocol_v4/core.rs [ported]: DELIVERY_PROFILES, PROTOCOL_V4_LIMITS, type ConversationRowTarget
- packages/shared/src/zcode-protocol-v4/cuaPermission.ts -> crates/zc-shared/src/zcode_protocol_v4/cua_permission.rs [ported]: type CuaPermissionObservation
- packages/shared/src/zcode-protocol-v4/input-intent.ts -> crates/zc-shared/src/zcode_protocol_v4/input_intent.rs [ported]: type ConversationInputIntent
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: parseSessionsIndexTopic, sessionsIndexReconcileParamsSchema, sessionsIndexReconcileResultSchema, type SessionSummary, type SessionsIndexReconcileParams, type SessionsIndexReconcileResult
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type ConversationSnapshot, type QueueItem
- packages/shared/src/zcode-protocol-v4/telemetry.ts -> crates/zc-shared/src/zcode_protocol_v4/telemetry.rs [ported]: type ConversationTelemetryFact
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: WORKFLOW_RUN_EVENTS_PAGE_LIMITS, parseConversationTopic, type ConversationOpenTiming, type ConversationTopicFrame, type RoutedTopicFrame, type RoutedTopicWireFrame, type SessionsIndexTopicFrame, type SubscribeAck, type V4AttachmentBeginResult, type V4AttachmentChunkResult, type V4AttachmentCommitResult, type V4AttachmentPreviewSourceResult, type V4AttachmentReadResult, type V4ConversationAttachmentReadResult, type V4ConversationAttachmentStatResult, type V4ConversationFileChangesResult, type V4ConversationFileRewindPreviewResult, type V4ConversationPlansResult, type V4ConversationRowsRangeResult, type V4ConversationWorkflowRunEventsResult, type V4ConversationWorkflowRunsResult, type WorkspaceConfigTopicFrame, v4AttachmentAbortParamsSchema, v4AttachmentBeginParamsSchema, v4AttachmentChunkParamsSchema, v4AttachmentCommitParamsSchema, v4AttachmentPreviewSourceParamsSchema, v4AttachmentPreviewSourceResultSchema, v4AttachmentReadParamsSchema, v4BackgroundBashOutputParamsSchema, v4ConnectionFlowParamsSchema, v4ConversationAttachmentReadParamsSchema, v4ConversationAttachmentReadResultSchema, v4ConversationAttachmentStatParamsSchema, v4ConversationAttachmentStatResultSchema, v4ConversationFileChangesParamsSchema, v4ConversationFileRewindPreviewParamsSchema, v4ConversationPlansParamsSchema, v4ConversationResyncParamsSchema, v4ConversationRowsRangeParamsSchema, v4ConversationSubscribeParamsSchema, v4ConversationUnsubscribeParamsSchema, v4ConversationWorkflowRunEventsParamsSchema, v4ConversationWorkflowRunEventsResultSchema, v4ConversationWorkflowRunsParamsSchema, v4ConversationWorkflowRunsResultSchema
- packages/shared/src/zcode-protocol-v4/wire-codec.ts -> crates/zc-shared/src/zcode_protocol_v4/wire_codec.rs [ported]: encodeTopicWireFrames, measureTopicNotificationEnvelopeBytes
- packages/shared/src/zcode-protocol-v4/workflow-artifacts.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs [ported]: WORKFLOW_ARTIFACT_LIMITS, type V4ConversationWorkflowRunArtifactDataResult, type V4ConversationWorkflowRunArtifactReadResult, type V4ConversationWorkflowRunArtifactsResult, v4ConversationWorkflowRunArtifactDataParamsSchema, v4ConversationWorkflowRunArtifactDataResultSchema, v4ConversationWorkflowRunArtifactReadParamsSchema, v4ConversationWorkflowRunArtifactReadResultSchema, v4ConversationWorkflowRunArtifactsParamsSchema, v4ConversationWorkflowRunArtifactsResultSchema
- packages/shared/src/zcode-protocol-v4/workflow-workspace.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_workspace.rs [ported]: WORKFLOW_WORKSPACE_LIMITS, type V4ConversationWorkflowRunNodeResultResult, type V4ConversationWorkflowRunWorkspaceResult, v4ConversationWorkflowRunNodeResultParamsSchema, v4ConversationWorkflowRunNodeResultResultSchema, v4ConversationWorkflowRunWorkspaceParamsSchema, v4ConversationWorkflowRunWorkspaceResultSchema
- packages/shared/src/zcode-protocol-v4/workspace-config.ts -> crates/zc-shared/src/zcode_protocol_v4/workspace_config.rs [ported]: parseWorkspaceConfigTopic, type WorkspaceConfigState
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/session-lifecycle-logging.test.ts, 219, 6
- apps/zcode-cli/packages/bootstrap/tests/v4-background-bash-output.test.ts, 32, 1
- apps/zcode-cli/packages/bootstrap/tests/v4-cold-resume.test.ts, 3397, 47
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway-sessions-index.test.ts, 1192, 24
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway-workspace-config.test.ts, 214, 8
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94
- apps/zcode-cli/packages/bootstrap/tests/v4-history-first.test.ts, 236, 8
- apps/zcode-cli/packages/bootstrap/tests/v4-native-attachments.test.ts, 1297, 29
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117
- apps/zcode-cli/packages/bootstrap/tests/v4-native-model-config.test.ts, 510, 23
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32
- apps/zcode-cli/packages/bootstrap/tests/v4-physical-delivery.test.ts, 61, 1
- apps/zcode-cli/packages/bootstrap/tests/v4-plugin-ui-background.test.ts, 198, 8

(e) what it does to the world (calls):
- timers 3: setInterval 1, setTimeout 2
- clock 11: Date.now 4, performance.now 7

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/model-config.ts

(a) 267 lines; ledger id 1777; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/model_config.rs (skeleton)

(b) exports (kind name line):
- function applyRequestedSessionConfig 182
- constant modelConfigHandlers 267

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/model_config_mutation.rs [skeleton]: runSessionModelConfigMutation
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs [skeleton]: V4CommandNoopError
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type CollaborationMode
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-model-config.test.ts, 510, 23

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts

(a) 166 lines; ledger id 1592; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs (skeleton)

(b) exports (kind name line):
- interface CanonicalCommandIntent 12
- function inputIntentMetadata 33
- function inputIntentMetadataFromCanonical 94
- function inputIntentMetadataFromQueueItem 135

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: commandAdmissionOf
- apps/zcode-cli/packages/contracts/src/index.ts -> crates/zc-contracts/src/index.rs [ported]: (whole module)
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type TurnInputIntentMetadata
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-v4/attachment-ref.ts -> crates/zc-shared/src/zcode_protocol_v4/attachment_ref.rs [ported]: type AttachmentRef
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap
- packages/shared/src/zcode-protocol-v4/snapshot.ts -> crates/zc-shared/src/zcode_protocol_v4/snapshot.rs [ported]: type QueueItem
- packages/shared/src/zcode-protocol-v4/submission.ts -> crates/zc-shared/src/zcode_protocol_v4/submission.rs [ported]: type SubmissionMode

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/queue-input-fidelity.test.ts, 81, 2
- apps/zcode-cli/packages/bootstrap/tests/transcript-hydration.test.ts, 3601, 73
- apps/zcode-cli/packages/bootstrap/tests/v4-input-admission.test.ts, 184, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts

(a) 500 lines; ledger id 1734; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/goal_compact.rs (skeleton)

(b) exports (kind name line):
- class V4GoalCompactRejectedError 28; public methods: constructor
- function startManualCompact 121
- function applyGoalCommand 306
- function parseGoalObjectiveFromCommandText 353
- constant goalCompactHandlers 500

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type SteerTurnOptions, type SubmitPromptOptions
- apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts -> crates/zc-bootstrap/src/session_execution/residency_lease.rs [skeleton]: runWithSessionResidencyFinalization
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: V4InputAdmissionRejectedError, applyHeldQueueDisposition, enqueueDeferredInputForBusyWork, resolveSubmittedExecutionState
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadata
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts

(a) 436 lines; ledger id 1736; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_flow.rs (skeleton)

(b) exports (kind name line):
- class V4SessionIdleTimeoutError 36; public methods: constructor
- function pauseActiveGoal 362
- function waitForSessionIdle 384
- function preemptActiveTurnAndWait 406
- constant sessionFlowHandlers 436

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts -> crates/zc-bootstrap/src/session_execution/model_context.rs [skeleton]: createModelExecutionContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs [skeleton]: mapAttachmentRefsToTurnAttachments
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: V4InputAdmissionRejectedError, applyHeldQueueDisposition, hasPromptInput, resolveOrdinaryQueueModelSelection, resolveSubmittedExecutionState
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadata
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: V4PromptRejectedError, resolveTurnAutomationId, startPromptTurn, turnBackgroundAttributionOf
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView, type V4TurnExecution
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs [skeleton]: V4CommandNoopError
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/canonical-intent-replay.ts

(a) 188 lines; ledger id 1797; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/canonical_intent_replay.rs (skeleton)

(b) exports (kind name line):
- function stableAttachmentRefs 27
- function preflightCanonicalIntent 95
- function startCanonicalIntent 125

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts -> crates/zc-bootstrap/src/session_execution/model_context.rs [skeleton]: createModelExecutionContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs [skeleton]: type mapAttachmentRefsToTurnAttachments
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/goal_compact.rs [skeleton]: applyGoalCommand
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: resolveOrdinaryQueueModelSelection, resolveSessionFallbackModelSelection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadataFromCanonical
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: preflightPromptTurn, startPreflightedPromptTurn
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView, type V4TurnExecution
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/product_projection.rs [skeleton]: type ConversationEditTarget
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts

(a) 93 lines; ledger id 1612; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs (skeleton)

(b) exports (kind name line):
- class V4SelectionSideChatRestrictedCommandError 20; public methods: constructor
- class V4CommandExecutor 31; public methods: constructor, execute, supports
- interface V4CommandAdmission 63
- interface V4CommandExecutionContext 69
- type V4AdmittedCommandEnvelope 74
- function commandAdmissionOf 79
- function commandExecutionContextOf 89
- class V4SessionNotFoundError 29; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/index.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/index.rs [skeleton]: NATIVE_HANDLERS
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: V4SessionNotFoundError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/guarded-interaction-lifecycle.test.ts, 287, 7
- apps/zcode-cli/packages/bootstrap/tests/v4-gateway.test.ts, 4918, 94
- apps/zcode-cli/packages/bootstrap/tests/v4-native-assistant-feedback.test.ts, 59, 2
- apps/zcode-cli/packages/bootstrap/tests/v4-native-attachments.test.ts, 1297, 29
- apps/zcode-cli/packages/bootstrap/tests/v4-native-commands.test.ts, 2091, 58
- apps/zcode-cli/packages/bootstrap/tests/v4-native-fork-edit-retry.test.ts, 1646, 35
- apps/zcode-cli/packages/bootstrap/tests/v4-native-goal-compact.test.ts, 517, 22
- apps/zcode-cli/packages/bootstrap/tests/v4-native-highspeed-metrics.test.ts, 70, 2
- apps/zcode-cli/packages/bootstrap/tests/v4-native-interaction-background.test.ts, 2710, 117
- apps/zcode-cli/packages/bootstrap/tests/v4-native-model-config.test.ts, 510, 23
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32
- apps/zcode-cli/packages/bootstrap/tests/v4-native-selection-side-chat.test.ts, 223, 4
- apps/zcode-cli/packages/bootstrap/tests/v4-native-session-mgmt.test.ts, 403, 17
- apps/zcode-cli/packages/bootstrap/tests/v4-retry-reminder-persistence.test.ts, 177, 1

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts

(a) 414 lines; ledger id 1775; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/fork_edit_retry.rs (skeleton)

(b) exports (kind name line):
- class V4RowTranslationError 37; public methods: constructor
- class V4ForkTargetNotLatestSegmentError 47; public methods: constructor
- class V4ForkTargetGuardError 58; public methods: constructor
- class V4EditTargetNotLatestError 69; public methods: constructor
- class V4RetryTargetNotLatestError 79; public methods: constructor
- constant forkEditRetryHandlers 410

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs [skeleton]: mapAttachmentRefsToTurnAttachments
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: commandAdmissionOf
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/canonical-intent-replay.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/canonical_intent_replay.rs [skeleton]: preflightCanonicalIntent, stableAttachmentRefs, startCanonicalIntent
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_flow.rs [skeleton]: preemptActiveTurnAndWait
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: V4InputAdmissionRejectedError, hasPromptInput
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: V4PromptRejectedError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost, type V4SessionRecordView
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type MessageId, type TurnId
- apps/zcode-cli/packages/contracts/src/rewind/index.ts -> crates/zc-contracts/src/rewind/index.rs [ported]: RewindStrategy
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: traceContextToLogContext
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-fork-edit-retry.test.ts, 1646, 35

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts

(a) 371 lines; ledger id 1613; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/queue.rs (skeleton)

(b) exports (kind name line):
- class V4QueueItemTextUnavailableError 31; public methods: constructor
- class V4QueueItemReservedError 38; public methods: constructor
- class V4QueuePromotionCommitError 46; public methods: constructor
- class V4QueueItemNotEditableError 54; public methods: constructor
- class V4QueuePromotionLeaseUnavailableError 62; public methods: constructor
- constant queueHandlers 364
- class V4SessionIdleTimeoutError 28; passed on from apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts -> crates/zc-bootstrap/src/session_execution/model_context.rs [skeleton]: createModelExecutionContext
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs [skeleton]: mapAttachmentRefsToTurnAttachments
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: commandExecutionContextOf
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/goal_compact.rs [skeleton]: V4GoalCompactRejectedError, applyGoalCommand, parseGoalObjectiveFromCommandText, startManualCompact
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_flow.rs [skeleton]: V4SessionIdleTimeoutError, preemptActiveTurnAndWait
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: resolveSessionFallbackModelSelection
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadataFromQueueItem
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: startPromptTurn
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/v4_gateway.rs [skeleton]: V4CommandNoopError
- packages/shared/src/highspeed.ts -> crates/zc-shared/src/highspeed.rs [ported]: isHighspeedProviderId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/v4-native-queue.test.ts, 1120, 32

(e) what it does to the world (calls):
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/assistant-feedback.ts

(a) 35 lines; ledger id 1780; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/assistant_feedback.rs (skeleton)

(b) exports (kind name line):
- constant assistantFeedbackHandlers 35

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/fork_edit_retry.rs [skeleton]: V4RowTranslationError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/file-rewind.ts

(a) 39 lines; ledger id 1776; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/file_rewind.rs (skeleton)

(b) exports (kind name line):
- constant fileRewindHandlers 39

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/fork_edit_retry.rs [skeleton]: V4RowTranslationError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type MessageId, type TurnId
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/highspeed-metrics.ts

(a) 46 lines; ledger id 1781; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/highspeed_metrics.rs (skeleton); FLAG zai?

(b) exports (kind name line):
- constant highspeedMetricsHandlers 46

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/fork_edit_retry.rs [skeleton]: V4RowTranslationError
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/selection-side-session.ts

(a) 84 lines; ledger id 1779; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/selection_side_session.rs (skeleton)

(b) exports (kind name line):
- constant selectionSideSessionHandlers 82

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: commandAdmissionOf
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadata
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: startPromptTurn
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-mgmt.ts

(a) 225 lines; ledger id 1778; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_mgmt.rs (skeleton)

(b) exports (kind name line):
- class V4SessionBusyError 169; public methods: constructor
- constant sessionMgmtHandlers 220

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/attachment_refs.rs [skeleton]: mapAttachmentRefsToTurnAttachments
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/executor.rs [skeleton]: commandAdmissionOf
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/model-config.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/model_config.rs [skeleton]: applyRequestedSessionConfig
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_admission.rs [skeleton]: V4InputAdmissionRejectedError, hasPromptInput, resolveSubmittedExecutionState
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/input_intent.rs [skeleton]: inputIntentMetadata
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/prompt_turn.rs [skeleton]: startPromptTurn
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/record_access.rs [skeleton]: requireRecord
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/types.rs [skeleton]: type V4CommandCoreHost
- packages/shared/src/zcode-protocol-v4/command.ts -> crates/zc-shared/src/zcode_protocol_v4/command.rs [ported]: type CommandEnvelope, type CommandPayloadMap, type CommandResult

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/index.ts

(a) 30 lines; ledger id 1730; Rust file crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/index.rs (skeleton)

(b) exports (kind name line):
- constant NATIVE_HANDLERS 16
- type NativeCommandType 30

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/assistant-feedback.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/assistant_feedback.rs [skeleton]: assistantFeedbackHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/file-rewind.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/file_rewind.rs [skeleton]: fileRewindHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/fork_edit_retry.rs [skeleton]: forkEditRetryHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/goal_compact.rs [skeleton]: goalCompactHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/highspeed-metrics.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/highspeed_metrics.rs [skeleton]: highspeedMetricsHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/interaction-background.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/interaction_background.rs [skeleton]: interactionBackgroundHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/model-config.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/model_config.rs [skeleton]: modelConfigHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/queue.rs [skeleton]: queueHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/selection-side-session.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/selection_side_session.rs [skeleton]: selectionSideSessionHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_flow.rs [skeleton]: sessionFlowHandlers
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-mgmt.ts -> crates/zc-bootstrap/src/zcode_protocol_v4/commands/handlers/session_mgmt.rs [skeleton]: sessionMgmtHandlers

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
