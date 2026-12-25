# Port sheet: zc-bootstrap app (the skeletons)

Written by lanes/t24/tools/queue_rest.c (sections (a) to (e) by the code of sheets5.c); paths of the original are relative to its root. Module verdicts: lanes/t24/tools/replacements-map.tsv, by NAMES (run 4); UNASSIGNED = not judged.

- Skeleton files: 66, lines: 15493; READY: 20 files, 2909 lines.
- Skeletons outside this directory that its files wait on: 0.
- Modules NONE FOUND or PARTLY that they wait on: 6 (node:child_process, node:crypto, node:fs/promises, node:os, node:path, node:readline).

## Queue order (PORT-QUEUE-REST.tsv: ledger layer, importers, path)

1. apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts (layer 0, waits)
2. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-source.ts (layer 0, READY)
3. apps/zcode-cli/packages/bootstrap/src/app/workflow-ask-epilogue.ts (layer 0, READY)
4. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts (layer 13, READY)
5. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lineage.ts (layer 13, READY)
6. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-sequence-capture.ts (layer 13, READY)
7. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-target.ts (layer 13, READY)
8. apps/zcode-cli/packages/bootstrap/src/app/workflow-git-world-read.ts (layer 13, READY)
9. apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts (layer 20, READY)
10. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts (layer 20, waits)
11. apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts (layer 20, READY)
12. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts (layer 20, waits)
13. apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts (layer 20, READY)
14. apps/zcode-cli/packages/bootstrap/src/app/workflow-world-read.ts (layer 20, waits)
15. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts (layer 20, READY)
16. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-label.ts (layer 20, READY)
17. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-phases.ts (layer 20, waits)
18. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-subagents.ts (layer 20, waits)
19. apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-tools.ts (layer 20, READY)
20. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts (layer 21, waits)
21. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-prepare.ts (layer 21, waits)
22. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-process.ts (layer 21, waits)
23. apps/zcode-cli/packages/bootstrap/src/app/workflow-artifact-publish.ts (layer 21, waits)
24. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts (layer 27, READY)
25. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts (layer 27, READY)
26. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-queries.ts (layer 27, READY)
27. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-workspace.ts (layer 27, READY)
28. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-read.ts (layer 28, waits)
29. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-elapsed.ts (layer 28, waits)
30. apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts (layer 32, waits)
31. apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts (layer 33, waits)
32. apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts (layer 50, READY)
33. apps/zcode-cli/packages/bootstrap/src/app/standalone-account-provider-runtime.ts (layer 50, waits)
34. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-activity.ts (layer 50, waits)
35. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-sink.ts (layer 50, READY)
36. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-concurrency.ts (layer 51, waits)
37. apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-model.ts (layer 51, READY)
38. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts (layer 52, waits) (circle scc 1332: ported as one step)
39. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts (layer 52, waits) (circle scc 1332: ported as one step)
40. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts (layer 52, waits) (circle scc 1332: ported as one step)
41. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts (layer 53, waits) (circle scc 1334: ported as one step)
42. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts (layer 53, waits) (circle scc 1334: ported as one step)
43. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-escalation.ts (layer 53, waits)
44. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-model-failure.ts (layer 53, waits)
45. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-bridge.ts (layer 53, waits)
46. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-profile.ts (layer 53, waits)
47. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-transcript.ts (layer 53, waits)
48. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-import.ts (layer 54, waits)
49. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lifecycle.ts (layer 54, waits)
50. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-reconcile.ts (layer 54, waits)
51. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-retune.ts (layer 54, waits)
52. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster.ts (layer 54, waits)
53. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-runtime.ts (layer 54, waits)
54. apps/zcode-cli/packages/bootstrap/src/app/workflow-driver.ts (layer 54, waits)
55. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts (layer 55, waits)
56. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-runtime.ts (layer 55, waits)
57. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts (layer 56, waits) (circle scc 1358: ported as one step)
58. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts (layer 56, waits) (circle scc 1358: ported as one step)
59. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-compile.ts (layer 56, waits) (circle scc 1358: ported as one step)
60. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-replay.ts (layer 56, waits) (circle scc 1358: ported as one step)
61. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-fill.ts (layer 56, waits) (circle scc 1358: ported as one step)
62. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-introspection.ts (layer 56, waits) (circle scc 1358: ported as one step)
63. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-submit.ts (layer 56, waits) (circle scc 1358: ported as one step)
64. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-tool-port.ts (layer 56, waits)
65. apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-snippet-service.ts (layer 57, waits)
66. apps/zcode-cli/packages/bootstrap/src/app/script-workflow-methods.ts (layer 57, waits)

## The files, each after the files of this directory that it imports

## apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts

(a) 55 lines; ledger id 1363; Rust file crates/zc-bootstrap/src/app/workflow_default_concurrency.rs (skeleton)

(b) exports (kind name line):
- constant WORKFLOW_DEFAULT_CONCURRENCY_MAX 16
- constant WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR 25
- function resolveWorkflowDefaultConcurrency 30
- function normalizeRunConcurrency 49

(c) leans on:
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: availableParallelism

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236
- apps/zcode-cli/packages/bootstrap/tests/workflow-concurrency-governor.test.ts, 751, 35

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-source.ts

(a) 194 lines; ledger id 1702; Rust file crates/zc-bootstrap/src/app/script_workflow_child_source.rs (skeleton)

(b) exports (kind name line):
- constant SCRIPT_WORKFLOW_CHILD_SOURCE 1

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-ask-epilogue.ts

(a) 47 lines; ledger id 1705; Rust file crates/zc-bootstrap/src/app/workflow_ask_epilogue.rs (skeleton)

(b) exports (kind name line):
- function qualityEpilogue 20

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts

(a) 233 lines; ledger id 1711; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_events.rs (skeleton)

(b) exports (kind name line):
- function instanceKey 53
- interface RosterWaitTrace 58
- interface RosterNodeTrace 66
- interface RosterPhaseTrace 80
- interface RosterSettlement 86
- interface RosterEventIndex 93
- function indexRosterEvents 113
- function laterOf 229

(c) leans on:
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type StoredEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lineage.ts

(a) 39 lines; ledger id 1579; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_lineage.rs (skeleton)

(b) exports (kind name line):
- function supersededByOf 20
- function lineageFields 31

(c) leans on:
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type RunStatus

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-sequence-capture.ts

(a) 59 lines; ledger id 1566; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_sequence_capture.rs (skeleton)

(b) exports (kind name line):
- function createJournalSequenceCapture 13

(c) leans on:
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunEvent, type StoredEvent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-sequence-capture.test.ts, 69, 1
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-target.ts

(a) 74 lines; ledger id 1772; Rust file crates/zc-bootstrap/src/app/workflow_driver_tool_target.rs (skeleton)

(b) exports (kind name line):
- interface ToolCallSummaryInput 36
- function summarizeToolCall 44
- function deriveToolTarget 55

(c) leans on:
- apps/zcode-cli/packages/dynamic-workflow/src/engine/ask-observation-types.ts ->  [ported]: LAST_TOOL_NAME_MAX_CHARS, LAST_TOOL_TARGET_MAX_CHARS, type AskLastTool

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-tool-activity.test.ts, 361, 17

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-git-world-read.ts

(a) 427 lines; ledger id 1585; Rust file crates/zc-bootstrap/src/app/workflow_git_world_read.rs (skeleton)

(b) exports (kind name line):
- interface GitStatusResult 53
- interface GitCommitResult 62
- constant GIT_LOG_PRETTY 83
- constant GIT_SHOW_PREFIX_ARGV 89
- constant GIT_STATUS_ARGV 95
- constant GIT_UNTRACKED_ARGV 108
- function gitChangedFilesPlan 226
- function gitDiffArgv 247
- function gitLogArgv 261
- function parseGitShowPrefix 266
- function parseGitStatusPorcelainV2 314
- function parseGitLog 379
- function parseGitPathList 406

(c) leans on:
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-git-world-read-real.test.ts, 129, 3

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts

(a) 162 lines; ledger id 1366; Rust file crates/zc-bootstrap/src/app/workflow_escalation_registry.rs (skeleton)

(b) exports (kind name line):
- interface ParkedQuestionInput 33
- interface WorkflowEscalationRegistry 48
- function createWorkflowEscalationRegistry 73

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowResolveQuestionResult, type DynamicWorkflowRunPendingQuestion

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-artifacts.test.ts, 805, 30
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-concurrency.test.ts, 879, 25
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-git-grep.test.ts, 965, 52
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-world-read-args.test.ts, 153, 5
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-world-run.test.ts, 212, 9
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.test.ts, 1263, 35
- apps/zcode-cli/packages/bootstrap/tests/workflow-escalation.test.ts, 488, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts

(a) 190 lines; ledger id 1561; Rust file crates/zc-bootstrap/src/app/script_workflow_meta.rs (skeleton)

(b) exports (kind name line):
- interface WorkflowScriptDocument 16
- function readWorkflowScriptDocument 24
- function stableHash 51

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: WorkflowScriptMetaSchema, type WorkflowScriptMeta
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: spawn
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: resolve

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/script-workflow.test.ts, 505, 6

(e) what it does to the world (calls):
- child processes 1: spawn 1
- timers 1: setTimeout 1
- environment 1: process.execPath 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts

(a) 186 lines; ledger id 1572; Rust file crates/zc-bootstrap/src/app/workflow_seat_gate.rs (skeleton)

(b) exports (kind name line):
- interface SeatGateSubagent 27
- interface SeatGateStats 33
- interface WorkflowRunSeatGate 39
- function createWorkflowRunSeatGate 69

(c) leans on:
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type ModelRequestAdmission
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type InstanceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6
- apps/zcode-cli/packages/bootstrap/tests/workflow-seat-gate.test.ts, 359, 16

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts

(a) 181 lines; ledger id 1565; Rust file crates/zc-bootstrap/src/app/script_workflow_utils.rs (skeleton)

(b) exports (kind name line):
- class WorkflowLimiter 14; public methods: constructor, run
- function buildAgentPrompt 44
- function parseStructuredResponse 57
- function mergedSignal 116
- function isScriptWorkflowStore 125
- function isRecord 131
- function serializeError 135
- function collectScriptWorkflowSessionStats 146
- function inferScriptWorkflowScope 169

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type ScriptWorkflowRunStats, type ScriptWorkflowStorePort, type WorkflowAgentCallInput
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, relative

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 1: homedir 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts

(a) 86 lines; ledger id 1364; Rust file crates/zc-bootstrap/src/app/workflow_actor_permission.rs (skeleton)

(b) exports (kind name line):
- type WorkflowSubagentPermissionMode 16
- function workflowSubagentPermissionModeOf 35
- function workflowSubagentPermissionModeField 46
- function parseWorkflowSubagentPermissionMode 57
- function workflowActorPermissionPolicy 71
- function workflowActorInteractionDescription 81

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type CollaborationMode
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type ActorRef, type PersonaSpec

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/script-workflow-child-runtime.test.ts, 1211, 25

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-world-read.ts

(a) 617 lines; ledger id 1368; Rust file crates/zc-bootstrap/src/app/workflow_world_read.rs (skeleton)

(b) exports (kind name line):
- interface WorldReadDeps 39
- function executeWorldRead 59
- function resolveWithinWorkspace 561
- function toWorkspaceRelative 588

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-git-world-read.ts -> crates/zc-bootstrap/src/app/workflow_git_world_read.rs [skeleton]: GIT_SHOW_PREFIX_ARGV, GIT_STATUS_ARGV, gitChangedFilesPlan, gitDiffArgv, gitLogArgv, parseGitLog, parseGitPathList, parseGitShowPrefix, parseGitStatusPorcelainV2, type GitCommitResult, type GitStatusResult
- apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts -> crates/zc-contracts/src/interfaces/execution_port.rs [ported]: type ExecutionPort
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/facade/registry.ts ->  [ported]: type WorldReadOp
- apps/zcode-cli/packages/dynamic-workflow/src/facade/world-read-caps.ts ->  [ported]: WORLD_READ_CAPS
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, relative, resolve, sep

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts

(a) 127 lines; ledger id 1564; Rust file crates/zc-bootstrap/src/app/script_workflow_format.rs (skeleton)

(b) exports (kind name line):
- function emptyScriptWorkflowStats 8
- function mergeScriptWorkflowStats 25
- function formatScriptWorkflowValidation 45
- function formatScriptWorkflowRun 63
- function formatScriptWorkflowList 80

(c) leans on:
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type ScriptWorkflowActivityRecord, type ScriptWorkflowRunRecord, type ScriptWorkflowRunStats, type WorkflowScriptMeta

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-label.ts

(a) 68 lines; ledger id 1578; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_label.rs (skeleton)

(b) exports (kind name line):
- constant DYNAMIC_WORKFLOW_RUN_LABEL_MAX_CHARS 16
- function resolveDynamicWorkflowRunLabel 27

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunSummary

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-label.test.ts, 71, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-phases.ts

(a) 83 lines; ledger id 1712; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_phases.rs (skeleton)

(b) exports (kind name line):
- function buildPhaseViews 25

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_events.rs [skeleton]: type RosterEventIndex
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-roster.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_roster_port.rs [ported]: type DynamicWorkflowRunPhaseView
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: type WorkflowRunNode, type WorkflowRunState

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-subagents.ts

(a) 184 lines; ledger id 1713; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_subagents.rs (skeleton)

(b) exports (kind name line):
- constant NODE_ROW_RUNNING 30
- function buildSubagentViews 49

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_events.rs [skeleton]: instanceKey, laterOf, type RosterEventIndex, type RosterNodeTrace
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-roster.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_roster_port.rs [ported]: type DynamicWorkflowRunSubagentAsk, type DynamicWorkflowRunSubagentState, type DynamicWorkflowRunSubagentView
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunPendingQuestion
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRecord, type NodeRecord
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: type WorkflowRunNode, type WorkflowRunState

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-tools.ts

(a) 58 lines; ledger id 1021; Rust file crates/zc-bootstrap/src/app/workflow_actor_tools.rs (skeleton)

(b) exports (kind name line):
- function workflowActorToolPolicy 56

(c) leans on:
- apps/zcode-cli/packages/contracts/src/tools/plan-mode.ts -> crates/zc-contracts/src/tools/plan_mode.rs [ported]: ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/read-session-context.ts -> crates/zc-contracts/src/tools/read_session_context.rs [ported]: READ_SESSION_CONTEXT_TOOL_NAME
- apps/zcode-cli/packages/contracts/src/tools/resolve-workflow-question.ts -> crates/zc-contracts/src/tools/resolve_workflow_question.rs [ported]: RESOLVE_WORKFLOW_QUESTION_TOOL_NAME

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236
- apps/zcode-cli/packages/bootstrap/tests/script-workflow-child-runtime.test.ts, 1211, 25
- apps/zcode-cli/packages/bootstrap/tests/workflow-actor-model.test.ts, 327, 23
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.live.test.ts, 479, 8
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.test.ts, 1263, 35
- apps/zcode-cli/packages/bootstrap/tests/workflow-escalation.test.ts, 488, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts

(a) 176 lines; ledger id 1568; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_launch_anchor.rs (skeleton)

(b) exports (kind name line):
- interface RunLaunchAnchor 25
- interface RunLaunch 38
- function readRunLaunchAnchor 82
- function readRunSubagentModel 100
- function readRunModelBindings 112
- function readRunSubagentPermissionMode 124
- function readRunScriptPath 144
- function resolveLaunchAnchor 165

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts -> crates/zc-bootstrap/src/app/workflow_actor_permission.rs [skeleton]: parseWorkflowSubagentPermissionMode, type WorkflowSubagentPermissionMode
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunEvent
- packages/shared/src/uuid.ts -> crates/zc-shared/src/uuid.rs [ported]: uuidv7

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-launch-anchor.test.ts, 124, 7

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-prepare.ts

(a) 46 lines; ledger id 1562; Rust file crates/zc-bootstrap/src/app/script_workflow_prepare.rs (skeleton)

(b) exports (kind name line):
- function prepareScriptWorkflowRun 11

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts -> crates/zc-bootstrap/src/app/script_workflow_format.rs [skeleton]: emptyScriptWorkflowStats
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts -> crates/zc-bootstrap/src/app/script_workflow_meta.rs [skeleton]: stableHash, type readWorkflowScriptDocument
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts -> crates/zc-bootstrap/src/app/script_workflow_utils.rs [skeleton]: inferScriptWorkflowScope
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type ScriptWorkflowRunRecord, type ScriptWorkflowStorePort

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-process.ts

(a) 188 lines; ledger id 1563; Rust file crates/zc-bootstrap/src/app/script_workflow_process.rs (skeleton)

(b) exports (kind name line):
- interface ScriptWorkflowChildRequest 9
- function runScriptWorkflowChild 25

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-source.ts -> crates/zc-bootstrap/src/app/script_workflow_child_source.rs [skeleton]: SCRIPT_WORKFLOW_CHILD_SOURCE
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts -> crates/zc-bootstrap/src/app/script_workflow_meta.rs [skeleton]: type WorkflowScriptDocument
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: spawn
- outside node:readline [NONE FOUND]: createInterface
- outside node:url [STANDS crates/zc-net/src/url.rs]: pathToFileURL

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/script-workflow.test.ts, 505, 6

(e) what it does to the world (calls):
- child processes 1: spawn 1
- environment 1: process.execPath 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-artifact-publish.ts

(a) 550 lines; ledger id 1704; Rust file crates/zc-bootstrap/src/app/workflow_artifact_publish.rs (skeleton)

(b) exports (kind name line):
- function executeArtifactPublish 76

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-world-read.ts -> crates/zc-bootstrap/src/app/workflow_world_read.rs [skeleton]: resolveWithinWorkspace, toWorkspaceRelative
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: isFileSystemPortError, type FileSystemPort, type FileSystemReadBytesResult
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts -> crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs [ported]: type ToolArtifactStorePort, type ToolArtifactWriteResult
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ArtifactPublishRequest, type ArtifactVersionRecord
- apps/zcode-cli/packages/dynamic-workflow/src/facade/artifact-caps.ts ->  [ported]: ARTIFACT_CAPS, ARTIFACT_ID_PATTERN
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: realpath
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: realpath 2
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts

(a) 167 lines; ledger id 1352; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowTaskLinkStore 16
- function isDynamicWorkflowTaskLinkStore 25
- function resolveDynamicWorkflowJournalStore 38
- function supportsNonTerminalRunQuery 79
- function supportsRunEnumeration 88
- interface DynamicWorkflowIntrospectableJournal 104
- function supportsRunLifeSpans 116
- function supportsEventPages 127
- function pageByCountOnly 138
- function supportsRunIntrospection 157

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_codecs.rs [ported]: type DwfRunSessionListItem
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-introspection.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_introspection.rs [ported]: type DwfRunIntrospectionQueries
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type CreateSessionTaskLinkInput
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunRecord, type StoredEvent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-elapsed.test.ts, 239, 10
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-replay.test.ts, 453, 11
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts

(a) 187 lines; ledger id 1576; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_projection.rs (skeleton)

(b) exports (kind name line):
- function artifactsOf 45

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-introspection.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_introspection.rs [ported]: type DwfRunIntrospectionQueries
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunArtifact, type DynamicWorkflowRunArtifactKind, type DynamicWorkflowRunArtifactVersion
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-artifacts-projection.test.ts, 415, 16

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-queries.ts

(a) 96 lines; ledger id 1351; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_queries.rs (skeleton)

(b) exports (kind name line):
- function supportsArtifactReads 31
- function listArtifactItemsFrom 46
- function artifactRowId 90

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-artifacts.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_artifacts.rs [ported]: type DwfArtifactItem
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-introspection.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_introspection.rs [ported]: type DwfRunIntrospectionQueries
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunArtifactItem
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type NodeRecord
- packages/shared/src/zcode-protocol-v4/workflow-artifacts.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_artifacts.rs [ported]: WORKFLOW_ARTIFACT_LIMITS

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-workspace.ts

(a) 233 lines; ledger id 1356; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_workspace.rs (skeleton)

(b) exports (kind name line):
- function supportsWorkspaceReads 45
- function listWorkspaceNodesFrom 66
- function readWorkspaceNodeResultFrom 118
- function boundWorkspaceResult 180

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_codecs.rs [ported]: type DwfWorldNodeRow
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-introspection.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_introspection.rs [ported]: type DwfRunIntrospectionQueries
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-workspace.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_workspace_port.rs [ported]: type DynamicWorkflowRunWorkspaceNode, type DynamicWorkflowRunWorkspaceNodeResult, type DynamicWorkflowRunWorkspaceNodeResultQuery, type DynamicWorkflowRunWorkspaceNodeSummary
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type NodeRecord

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-workspace.test.ts, 315, 12

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-read.ts

(a) 122 lines; ledger id 1349; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_read.rs (skeleton)

(b) exports (kind name line):
- function readWorkflowArtifactBytes 56

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-queries.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_queries.rs [skeleton]: artifactRowId, supportsArtifactReads
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunArtifactBytes
- apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts -> crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs [ported]: type ToolArtifactStorePort
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-elapsed.ts

(a) 56 lines; ledger id 1577; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_elapsed.rs (skeleton)

(b) exports (kind name line):
- function runLineageActiveMs 36

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: supportsRunLifeSpans
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-elapsed.test.ts, 239, 10

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts

(a) 468 lines; ledger id 1015; Rust file crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs (skeleton)

(b) exports (kind name line):
- function workflowConcurrencyKey 38
- interface WorkflowConcurrencyPort 57
- function createWorkflowConcurrencyGovernor 131
- function getWorkflowConcurrencyGovernor 463

(c) leans on:
- apps/zcode-cli/packages/adapters/src/model/workflow-model-failure-policy.ts -> crates/zc-adapters/src/model/workflow_model_failure_policy.rs [ported]: resolveWorkflowModelFailurePolicy
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR, resolveWorkflowDefaultConcurrency
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: ModelErrorCode, type ModelNetworkStatusEvent, type ModelRequestAdmission, type ModelRequestAdmissionTicket, type ModelRequestFailedStatusEvent, type ModelRequestTarget
- apps/zcode-cli/packages/dynamic-workflow/src/engine/concurrency.ts ->  [ported]: ConcurrencyController, type ConcurrencyControllerSnapshot, type ConcurrencyThrottleReason
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ConcurrencyChange

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236
- apps/zcode-cli/packages/bootstrap/tests/workflow-concurrency-governor.test.ts, 751, 35
- apps/zcode-cli/packages/bootstrap/tests/workflow-concurrency-tool-traffic.test.ts, 294, 2
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-concurrency.test.ts, 879, 25
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts

(a) 87 lines; ledger id 1571; Rust file crates/zc-bootstrap/src/app/workflow_run_control.rs (skeleton)

(b) exports (kind name line):
- interface WorkflowRunControl 22
- function createWorkflowRunControl 50
- function runBoundTarget 76

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts -> crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs [skeleton]: type WorkflowConcurrencyPort
- apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts -> crates/zc-bootstrap/src/app/workflow_seat_gate.rs [skeleton]: type WorkflowRunSeatGate
- apps/zcode-cli/packages/dynamic-workflow-runtime/src/harness.ts ->  [ported]: type RunControlBinding
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-holes.ts ->  [ported]: type FillHoleResult, type HoleFill, type OpenHole

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6
- apps/zcode-cli/packages/bootstrap/tests/workflow-run-control.test.ts, 122, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts

(a) 182 lines; ledger id 1362; Rust file crates/zc-bootstrap/src/app/workflow_actor_transcript.rs (skeleton)

(b) exports (kind name line):
- interface ActorTranscriptStore 40
- function countActorTranscript 52
- function seedActorTranscript 96

(c) leans on:
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type MessageInfo, type MessagePart, type MessageWithParts
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createMessageId, createPartId, type MessageId, type PartId, type SessionId
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/core/src/runtime/helpers/steering.ts -> crates/zc-core/src/runtime/helpers/steering.rs [ported]: cloneMessageForFork, clonePartForFork
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ActorSessionSeed

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-import.test.ts, 828, 39
- apps/zcode-cli/packages/bootstrap/tests/workflow-actor-transcript.test.ts, 290, 7
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.test.ts, 1263, 35

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/standalone-account-provider-runtime.ts

(a) 327 lines; ledger id 1035; Rust file crates/zc-bootstrap/src/app/standalone_account_provider_runtime.rs (skeleton)

(b) exports (kind name line):
- interface StandaloneCodingPlanProvider 24
- function readStandaloneCodingPlanProviders 30
- function resolveStandaloneCodingPlanProvider 73
- function standaloneAccountIdentityCredentialKey 88
- function standaloneAccountAuthSourceCredentialKey 94
- function standaloneAccountProviderCredentialKey 104
- function createStandaloneAccountIdentityFromSecret 116
- function readStandaloneAccountProviderConfigSnapshot 122
- function hasStandaloneCodingPlanAccess 184
- function createStandaloneProviderRuntimeHeadersPort 195

(c) leans on:
- apps/zcode-cli/packages/adapters/src/auth/coding-plan-api-key.ts -> crates/zc-adapters/src/auth/coding_plan_api_key.rs [ported]: createCodingPlanApiKeyResolver
- apps/zcode-cli/packages/adapters/src/auth/shared-credentials.ts -> crates/zc-adapters/src/auth/shared_credentials.rs [ported]: SHARED_ZCODE_CREDENTIAL_KEYS, type SharedZCodeCredentialStore
- apps/zcode-cli/packages/adapters/src/config/config-factory.ts -> crates/zc-adapters/src/config/config_factory.rs [ported]: createConfig
- apps/zcode-cli/packages/adapters/src/http/index.ts -> crates/zc-adapters/src/http/index.rs [ported]: createNodeHttpClientAdapter
- apps/zcode-cli/packages/core/src/runtime/types.ts -> crates/zc-core/src/runtime/types.rs [ported]: type ProviderRuntimeHeadersPort
- packages/provider-node/src/runtime-paths.ts -> crates/zc-provider-node/src/runtime_paths.rs [ported]: ZCODE_BUILTIN_PROVIDER_CONFIG_FILE_ENV
- packages/provider-node/src/zcode-builtin-provider-config-source.ts -> crates/zc-provider-node/src/zcode_builtin_provider_config_source.rs [ported]: NodeZCodeBuiltinProviderConfigSource
- packages/provider/src/config-service.ts -> crates/zc-provider/src/config_service.rs [ported]: type ProviderConfigLayerSnapshot
- packages/provider/src/config/provider-config.ts -> crates/zc-provider/src/config/provider_config.rs [ported]: ProviderConfig, ProviderConfigMap, ZhipuAccountAccessConfig
- packages/provider/src/sources.ts -> crates/zc-provider/src/sources.rs [ported]: createAccountProviderConfigSnapshot, type AccountProviderConfigSnapshot
- packages/shared/src/model-provider-family.ts -> crates/zc-shared/src/model_provider_family.rs [ported]: type ProviderFamilyDomain
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/auth-login.test.ts, 531, 8
- apps/zcode-cli/packages/bootstrap/tests/process-provider-registry-runtime.test.ts, 832, 12
- apps/zcode-cli/packages/bootstrap/tests/standalone-project-token.test.ts, 233, 8
- apps/zcode-cli/packages/cli/tests/tui-login-polling.test.ts, 520, 10

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-activity.ts

(a) 164 lines; ledger id 1714; Rust file crates/zc-bootstrap/src/app/workflow_driver_tool_activity.rs (skeleton)

(b) exports (kind name line):
- interface ActorToolCounts 47
- function createActorToolActivity 76

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-target.ts -> crates/zc-bootstrap/src/app/workflow_driver_tool_target.rs [skeleton]: summarizeToolCall
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent, type ToolCallScheduledPayload, type ToolCallStartedPayload
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/tools/contract.ts -> crates/zc-contracts/src/tools/contract.rs [ported]: isWorkspaceMutatingToolCall, isWorldTouchingToolCall
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow/src/engine/ask-observation-types.ts ->  [ported]: type AskLastTool

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-tool-activity.test.ts, 361, 17

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-sink.ts

(a) 88 lines; ledger id 1018; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_progress_sink.rs (skeleton)

(b) exports (kind name line):
- function createDynamicWorkflowRunProgressSink 43

(c) leans on:
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type DynamicWorkflowRunProgressPayload
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-progress-sink.test.ts, 172, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-concurrency.ts

(a) 396 lines; ledger id 1580; Rust file crates/zc-bootstrap/src/app/workflow_driver_concurrency.rs (skeleton)

(b) exports (kind name line):
- interface ActorModelActivity 61
- function createActorModelActivity 109
- constant WORKFLOW_STALL_NOTIFY_AFTER_MS 292
- interface WorkflowClock 295
- interface RunStallClock 317
- function createRunStallClock 324

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts -> crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs [skeleton]: type WorkflowConcurrencyPort, workflowConcurrencyKey
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-activity.ts -> crates/zc-bootstrap/src/app/workflow_driver_tool_activity.rs [skeleton]: createActorToolActivity, type ActorToolCounts
- apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts -> crates/zc-bootstrap/src/app/workflow_seat_gate.rs [skeleton]: type WorkflowRunSeatGate
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: SessionEventType, type SessionEvent
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type ModelNetworkStatusEvent, type ModelRequestAdmission
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow/src/engine/ask-observation-types.ts ->  [ported]: type AskLastTool, type AskProgress
- apps/zcode-cli/packages/dynamic-workflow/src/engine/run-terminal.ts ->  [ported]: type RunStallInfo
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type AskWaitInfo, type InstanceRef

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-concurrency-tool-traffic.test.ts, 294, 2
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-concurrency.test.ts, 879, 25

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-model.ts

(a) 196 lines; ledger id 1020; Rust file crates/zc-bootstrap/src/app/workflow_actor_model.rs (skeleton)

(b) exports (kind name line):
- class WorkflowActorPinnedModelError 64; public methods: constructor
- class WorkflowActorModelUnboundError 80; public methods: constructor
- function resolveActorPersonaModel 101
- function workflowActorModelPolicy 157

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/provider-registry-selection.ts -> crates/zc-bootstrap/src/app/provider_registry_selection.rs [ported]: parseProviderQualifiedModelSelection
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: parseModelPickerValue, type ModelSelection

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236
- apps/zcode-cli/packages/bootstrap/tests/workflow-actor-model.test.ts, 327, 23

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-runtime.ts

(a) 300 lines; ledger id 1019; Rust file crates/zc-bootstrap/src/app/script_workflow_child_runtime.rs (skeleton)

(b) exports (kind name line):
- interface ScriptWorkflowAgentRuntimeDeps 42
- function createScriptWorkflowAgentRuntime 72
- function createWorkflowChildSkillPort 283

(c) leans on:
- apps/zcode-cli/packages/adapters/src/config/config-factory.ts -> crates/zc-adapters/src/config/config_factory.rs [ported]: type ConfigResult
- apps/zcode-cli/packages/adapters/src/context/index.ts -> crates/zc-adapters/src/context/index.rs [ported]: createNodeContextSourceAdapter
- apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter.ts -> crates/zc-adapters/src/exec/node_execution_adapter.rs [ported]: createNodeExecutionAdapter
- apps/zcode-cli/packages/adapters/src/fs/index.ts -> crates/zc-adapters/src/fs/index.rs [ported]: createNodeFileSystemAdapter
- apps/zcode-cli/packages/adapters/src/http/index.ts -> crates/zc-adapters/src/http/index.rs [ported]: createNodeWebFetchHttpClientAdapter
- apps/zcode-cli/packages/adapters/src/skills/index.ts -> crates/zc-adapters/src/skills/index.rs [ported]: createNodeSkillAdapter
- apps/zcode-cli/packages/bootstrap/src/app/provider-registry-selection.ts -> crates/zc-bootstrap/src/app/provider_registry_selection.rs [ported]: parseProviderQualifiedModelSelection
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type ZCodeAppOptions
- apps/zcode-cli/packages/bootstrap/src/skill-command-overrides.ts -> crates/zc-bootstrap/src/skill_command_overrides.rs [ported]: collectDisabledPaths
- apps/zcode-cli/packages/contracts/src/interfaces/browser-control.port.ts -> crates/zc-contracts/src/interfaces/browser_control_port.rs [ported]: type BrowserControlPort
- apps/zcode-cli/packages/contracts/src/interfaces/context-source.port.ts -> crates/zc-contracts/src/interfaces/context_source_port.rs [ported]: type ContextSourcePort
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/contracts/src/interfaces/http-client.port.ts -> crates/zc-contracts/src/interfaces/http_client_port.rs [ported]: type HttpClientPort
- apps/zcode-cli/packages/contracts/src/interfaces/image-processor.port.ts -> crates/zc-contracts/src/interfaces/image_processor_port.rs [ported]: type ImageProcessorPort
- apps/zcode-cli/packages/contracts/src/interfaces/mcp.port.ts -> crates/zc-contracts/src/interfaces/mcp_port.rs [ported]: type McpPort
- apps/zcode-cli/packages/contracts/src/interfaces/pdf-document.port.ts -> crates/zc-contracts/src/interfaces/pdf_document_port.rs [ported]: type PdfDocumentPort
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts -> crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs [ported]: type ToolArtifactStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts -> crates/zc-contracts/src/interfaces/workflow_escalate_port.rs [ported]: type WorkflowEscalatePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts -> crates/zc-contracts/src/interfaces/workflow_submit_port.rs [ported]: type WorkflowSubmitPort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type JsonSchema, type ModelRequestAdmission
- apps/zcode-cli/packages/contracts/src/skills/index.ts -> crates/zc-contracts/src/skills/index.rs [ported]: type SkillPort, type SkillRoot
- apps/zcode-cli/packages/contracts/src/telemetry/agent-execution.ts -> crates/zc-contracts/src/telemetry/agent_execution.rs [ported]: type AgentExecutionTelemetryPort
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type WorkflowAgentCallInput
- apps/zcode-cli/packages/core/src/permission/service.ts -> crates/zc-core/src/permission/service.rs [ported]: type PermissionService
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: AgentRuntime
- apps/zcode-cli/packages/core/src/runtime/helpers/child-client-ports.ts -> crates/zc-core/src/runtime/helpers/child_client_ports.rs [ported]: type ChildClientPortsContext
- apps/zcode-cli/packages/core/src/runtime/types.ts -> crates/zc-core/src/runtime/types.rs [ported]: type AgentRuntimeConfig, type AgentRuntimeDeps
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: tmpdir

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/app-subagent-legacy-init.test.ts, 429, 9
- apps/zcode-cli/packages/bootstrap/tests/script-workflow-child-runtime.test.ts, 1211, 25
- apps/zcode-cli/packages/bootstrap/tests/visualize-skill-gate.test.ts, 143, 5

(e) what it does to the world (calls):
- environment 3: process.env 2, tmpdir 1

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-runtime.ts

(a) 414 lines; ledger id 1346; Rust file crates/zc-bootstrap/src/app/script_workflow_runtime.rs (skeleton)

(b) exports (kind name line):
- interface ScriptWorkflowRuntimeDeps 46
- class ScriptWorkflowRuntime 56; public methods: constructor, list, resume, run, status, validate

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-runtime.ts -> crates/zc-bootstrap/src/app/script_workflow_child_runtime.rs [skeleton]: createScriptWorkflowAgentRuntime, type ScriptWorkflowAgentRuntimeDeps
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts -> crates/zc-bootstrap/src/app/script_workflow_format.rs [skeleton]: emptyScriptWorkflowStats, formatScriptWorkflowList, formatScriptWorkflowRun, formatScriptWorkflowValidation, mergeScriptWorkflowStats
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts -> crates/zc-bootstrap/src/app/script_workflow_meta.rs [skeleton]: readWorkflowScriptDocument, stableHash
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-prepare.ts -> crates/zc-bootstrap/src/app/script_workflow_prepare.rs [skeleton]: prepareScriptWorkflowRun
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-process.ts -> crates/zc-bootstrap/src/app/script_workflow_process.rs [skeleton]: runScriptWorkflowChild, type ScriptWorkflowChildRequest
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts -> crates/zc-bootstrap/src/app/script_workflow_utils.rs [skeleton]: WorkflowLimiter, buildAgentPrompt, collectScriptWorkflowSessionStats, isRecord, isScriptWorkflowStore, mergedSignal, parseStructuredResponse, serializeError
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type PrepareUserExecutionBoundary
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: resolveWorkflowDefaultConcurrency
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createSessionId, type SessionId
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: createChildTraceContext, type TraceContext
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: WorkflowAgentCallInputSchema, type ScriptWorkflowActivityRecord, type ScriptWorkflowRunRecord, type ScriptWorkflowRunStats, type ScriptWorkflowRunStatus, type ScriptWorkflowStorePort, type WorkflowAgentCallInput

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 6: Date.now 6

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-tool-port.ts

(a) 411 lines; ledger id 1347; Rust file crates/zc-bootstrap/src/app/script_workflow_tool_port.rs (skeleton)

(b) exports (kind name line):
- function createScriptWorkflowToolPort 39

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-meta.ts -> crates/zc-bootstrap/src/app/script_workflow_meta.rs [skeleton]: readWorkflowScriptDocument
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-runtime.ts -> crates/zc-bootstrap/src/app/script_workflow_runtime.rs [skeleton]: type ScriptWorkflowRuntime
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts -> crates/zc-bootstrap/src/app/script_workflow_utils.rs [skeleton]: isScriptWorkflowStore
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType, createCoreError
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: isFileSystemPortError, type FileSystemPort
- apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts -> crates/zc-contracts/src/interfaces/session_store_port.rs [ported]: type SessionStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/workflow.port.ts -> crates/zc-contracts/src/interfaces/workflow_port.rs [ported]: type WorkflowPort, type WorkflowStartRequest, type WorkflowTaskSnapshot, type WorkflowTaskStatus
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/contracts/src/tools/workflow.ts -> crates/zc-contracts/src/tools/workflow.rs [ported]: WORKFLOW_RUN_ID_PATTERN, type WorkflowOutput
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type ScriptWorkflowRunStatus
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join, resolve

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/script-workflow.test.ts, 505, 6

(e) what it does to the world (calls):
- environment 1: homedir 1
- clock 3: new Date() 3

## apps/zcode-cli/packages/bootstrap/src/app/script-workflow-methods.ts

(a) 76 lines; ledger id 1013; Rust file crates/zc-bootstrap/src/app/script_workflow_methods.rs (skeleton)

(b) exports (kind name line):
- function createScriptWorkflowBridge 32

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-runtime.ts -> crates/zc-bootstrap/src/app/script_workflow_runtime.rs [skeleton]: ScriptWorkflowRuntime, type ScriptWorkflowRuntimeDeps
- apps/zcode-cli/packages/bootstrap/src/app/script-workflow-tool-port.ts -> crates/zc-bootstrap/src/app/script_workflow_tool_port.rs [skeleton]: createScriptWorkflowToolPort
- apps/zcode-cli/packages/bootstrap/src/app/types.ts -> crates/zc-bootstrap/src/app/types.rs [ported]: type SubmitPromptOptions, type ZCodeApp

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts

(a) 265 lines; ledger id 1365; Rust file crates/zc-bootstrap/src/app/workflow_driver_types.rs (skeleton)

(b) exports (kind name line):
- interface Deferred 40
- type ActorRuntimeFactory 58
- interface AgentRuntimeWorkflowDriverDeps 93
- interface SessionState 206

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts -> crates/zc-bootstrap/src/app/workflow_actor_transcript.rs [skeleton]: type ActorTranscriptStore
- apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts -> crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs [skeleton]: type WorkflowConcurrencyPort
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_driver_concurrency.rs [skeleton]: type ActorModelActivity, type WorkflowClock
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts -> crates/zc-bootstrap/src/app/workflow_driver_quiescence.rs [skeleton]: type ActorSessionQuiescence
- apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts -> crates/zc-bootstrap/src/app/workflow_escalation_registry.rs [skeleton]: type WorkflowEscalationRegistry
- apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts -> crates/zc-bootstrap/src/app/workflow_seat_gate.rs [skeleton]: type WorkflowRunSeatGate
- apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts -> crates/zc-contracts/src/interfaces/execution_port.rs [ported]: type ExecutionPort
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts -> crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs [ported]: type ToolArtifactStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts -> crates/zc-contracts/src/interfaces/workflow_escalate_port.rs [ported]: type WorkflowEscalatePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts -> crates/zc-contracts/src/interfaces/workflow_submit_port.rs [ported]: type SubmitVerdict, type WorkflowSubmitPort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type ModelRequestAdmission
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ActorSessionSeed
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRef, type InstanceRef, type JournalStorePort, type PersonaSpec, type RunEvent, type SessionRef
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: type ActorSubmitProfile

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.live.test.ts, 479, 8

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts

(a) 264 lines; ledger id 1703; Rust file crates/zc-bootstrap/src/app/workflow_driver_helpers.rs (skeleton)

(b) exports (kind name line):
- function defer 29
- function mintActorSessionId 53
- constant MAX_ESCALATIONS_PER_ASK 84
- constant ESCALATION_BUDGET_EXHAUSTED 87
- function questionIdFragments 93
- function effectiveActorName 115
- function normalizeEscalationContext 121
- constant NUDGE_PROMPT 127
- function schemaEpilogue 135
- constant TYPED_TOOL_EPILOGUE 153
- function mapViolations 161
- function rejectWith 166
- function statsFromTurn 184
- function isTurnCancelled 195
- function toWorkflowError 204
- constant PROVIDER_STOP_RAW_MESSAGE_MAX_CHARS 213
- constant TRANSIENT_CONTINUE_PROMPT 216
- function transientBackoffMs 223
- function readRetryAfterMs 229
- function subagentLabel 239
- constant defaultSchedule 243
- function reportTurnObservations 256

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-activity.ts -> crates/zc-bootstrap/src/app/workflow_driver_tool_activity.rs [skeleton]: type ActorToolCounts
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type Deferred, type SessionState
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: createSessionId, type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts -> crates/zc-contracts/src/interfaces/workflow_submit_port.rs [ported]: type SubmitVerdict, type SubmitViolation
- apps/zcode-cli/packages/core/src/runtime/types.ts -> crates/zc-core/src/runtime/types.rs [ported]: type TurnResult
- apps/zcode-cli/packages/dynamic-workflow/src/engine/ask-observation-types.ts ->  [ported]: type AskStats
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type ActorRef, type InstanceRef, type PersonaSpec, type WorkflowReportSink
- apps/zcode-cli/packages/dynamic-workflow/src/schema/types.ts ->  [ported]: type Violation

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-replay.test.ts, 453, 11
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-submit-profile.test.ts, 181, 7
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-tool-activity.test.ts, 361, 17
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.test.ts, 1263, 35

(e) what it does to the world (calls):
- timers 1: setTimeout 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts

(a) 196 lines; ledger id 1569; Rust file crates/zc-bootstrap/src/app/workflow_driver_quiescence.rs (skeleton)

(b) exports (kind name line):
- constant AMEND_TRANSCRIPT_QUIESCE_MS 68
- interface ActorSessionQuiescence 71
- interface ActorSessionQuiescenceLedger 83
- function createActorSessionQuiescence 100
- function releaseActorSessions 150

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_driver_concurrency.rs [skeleton]: type WorkflowClock
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: defaultSchedule
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps, type SessionState

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-quiescence.test.ts, 128, 6

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-escalation.ts

(a) 214 lines; ledger id 1708; Rust file crates/zc-bootstrap/src/app/workflow_driver_escalation.rs (skeleton)

(b) exports (kind name line):
- interface EscalationHost 40
- function respondToParkedEscalation 57
- function withdrawSessionEscalations 94
- function makeSessionEscalatePort 118

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: ESCALATION_BUDGET_EXHAUSTED, MAX_ESCALATIONS_PER_ASK, defer, effectiveActorName, normalizeEscalationContext, questionIdFragments
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps, type SessionState
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts -> crates/zc-contracts/src/interfaces/workflow_escalate_port.rs [ported]: type EscalateQuestionRequest, type WorkflowEscalateOutcome, type WorkflowEscalatePort
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type ActorRef, type PersonaSpec, type RunEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 1: Date.now 1

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-model-failure.ts

(a) 155 lines; ledger id 1707; Rust file crates/zc-bootstrap/src/app/workflow_driver_model_failure.rs (skeleton)

(b) exports (kind name line):
- interface ModelFailureHost 32
- function handleModelTurnFailure 43

(c) leans on:
- apps/zcode-cli/packages/adapters/src/model/workflow-model-failure-policy.ts -> crates/zc-adapters/src/model/workflow_model_failure_policy.rs [ported]: inspectWorkflowModelFailure, type WorkflowModelFailureInspection
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: PROVIDER_STOP_RAW_MESSAGE_MAX_CHARS, TRANSIENT_CONTINUE_PROMPT, defaultSchedule, readRetryAfterMs, subagentLabel, transientBackoffMs
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps, type SessionState
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/run-terminal.ts ->  [ported]: type ProviderStopDetails
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type InstanceRef, type WorkflowReportSink

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-bridge.ts

(a) 73 lines; ledger id 1709; Rust file crates/zc-bootstrap/src/app/workflow_driver_submit_bridge.rs (skeleton)

(b) exports (kind name line):
- interface SubmitBridgeHost 27
- function makeSessionSubmitPort 37

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: defer, rejectWith
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type SessionState
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts -> crates/zc-contracts/src/interfaces/workflow_submit_port.rs [ported]: type SubmitResultRequest, type SubmitVerdict, type WorkflowSubmitPort
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type WorkflowReportSink

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-profile.ts

(a) 73 lines; ledger id 1706; Rust file crates/zc-bootstrap/src/app/workflow_driver_submit_profile.rs (skeleton)

(b) exports (kind name line):
- function ensureSubmitProfileFits 34

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps, type SessionState
- apps/zcode-cli/packages/core/src/tool/handlers/submit-result.ts -> crates/zc-core/src/tool/handlers/submit_result.rs [ported]: submitResultToolEntry
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/hash.ts ->  [ported]: canonicalJson
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type AskMessage, type InstanceRef, type WorkflowReportSink
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: GENERIC_SUBMIT_PROFILE

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-transcript.ts

(a) 132 lines; ledger id 1710; Rust file crates/zc-bootstrap/src/app/workflow_driver_transcript.rs (skeleton)

(b) exports (kind name line):
- function seedActorSession 43
- function countSessionTranscript 72
- function journalAskMessageBoundary 108

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts -> crates/zc-bootstrap/src/app/workflow_actor_transcript.rs [skeleton]: countActorTranscript, seedActorTranscript
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps, type SessionState
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ActorSessionSeed
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type InstanceRef

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/workflow-driver.ts

(a) 597 lines; ledger id 1570; Rust file crates/zc-bootstrap/src/app/workflow_driver.rs (skeleton)

(b) exports (kind name line):
- function createAgentRuntimeWorkflowDriver 590
- function mintActorSessionId 596; passed on from apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts
- type ActorRuntimeFactory 597; passed on from apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/workflow-artifact-publish.ts -> crates/zc-bootstrap/src/app/workflow_artifact_publish.rs [skeleton]: executeArtifactPublish
- apps/zcode-cli/packages/bootstrap/src/app/workflow-ask-epilogue.ts -> crates/zc-bootstrap/src/app/workflow_ask_epilogue.rs [skeleton]: qualityEpilogue
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_driver_concurrency.rs [skeleton]: createActorModelActivity, createRunStallClock, type RunStallClock
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-escalation.ts -> crates/zc-bootstrap/src/app/workflow_driver_escalation.rs [skeleton]: makeSessionEscalatePort, respondToParkedEscalation, type EscalationHost, withdrawSessionEscalations
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: NUDGE_PROMPT, TYPED_TOOL_EPILOGUE, effectiveActorName, isTurnCancelled, mapViolations, mintActorSessionId, reportTurnObservations, schemaEpilogue, toWorkflowError
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-model-failure.ts -> crates/zc-bootstrap/src/app/workflow_driver_model_failure.rs [skeleton]: handleModelTurnFailure, type ModelFailureHost
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts -> crates/zc-bootstrap/src/app/workflow_driver_quiescence.rs [skeleton]: createActorSessionQuiescence, releaseActorSessions, type ActorSessionQuiescenceLedger
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-bridge.ts -> crates/zc-bootstrap/src/app/workflow_driver_submit_bridge.rs [skeleton]: makeSessionSubmitPort, type SubmitBridgeHost
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-submit-profile.ts -> crates/zc-bootstrap/src/app/workflow_driver_submit_profile.rs [skeleton]: ensureSubmitProfileFits
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-transcript.ts -> crates/zc-bootstrap/src/app/workflow_driver_transcript.rs [skeleton]: countSessionTranscript, journalAskMessageBoundary, seedActorSession
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type ActorRuntimeFactory, type AgentRuntimeWorkflowDriverDeps, type SessionState
- apps/zcode-cli/packages/bootstrap/src/app/workflow-world-read.ts -> crates/zc-bootstrap/src/app/workflow_world_read.rs [skeleton]: executeWorldRead
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts -> crates/zc-contracts/src/interfaces/workflow_escalate_port.rs [ported]: type WorkflowEscalatePort
- apps/zcode-cli/packages/core/src/runtime/types.ts -> crates/zc-core/src/runtime/types.rs [ported]: type TurnResult
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ActorSessionSeed
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type ActorRef, type ArtifactPublishRequest, type ArtifactVersionRecord, type AskMessage, type InstanceRef, type JournalStorePort, type PersonaSpec, type RunEvent, type SessionRef, type SubmitVerdict, type WorkflowDriver, type WorkflowReportSink
- apps/zcode-cli/packages/dynamic-workflow/src/facade/registry.ts ->  [ported]: type WorldReadOp
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: GENERIC_SUBMIT_PROFILE

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-artifacts.test.ts, 805, 30
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-concurrency.test.ts, 879, 25
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-git-grep.test.ts, 965, 52
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-seat-gate.test.ts, 290, 6
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-world-read-args.test.ts, 153, 5
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver-world-run.test.ts, 212, 9
- apps/zcode-cli/packages/bootstrap/tests/workflow-driver.test.ts, 1263, 35
- apps/zcode-cli/packages/bootstrap/tests/workflow-escalation.test.ts, 488, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts

(a) 666 lines; ledger id 1357; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs (skeleton)

(b) exports (kind name line):
- interface RunRegistryEntry 52
- constant TERMINAL_RUN_STATUSES 148
- function snapshotOf 163
- function runConcurrencyField 267
- function runSubagentModelField 286
- function runModelBindingsField 293
- function runScriptPathField 307
- function journalRunSummary 436
- function registryRunSummary 472
- function terminalResultField 500
- function terminalErrorField 520
- function toLogTailEntry 571
- function settleOrAbort 583
- constant INTERRUPTED_FAILURE_CODE 612
- function isResumableRecord 620
- function isResumableSettlement 628
- function toSessionSummary 639
- function artifactsOf 49; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_codecs.rs [ported]: type DwfRunListItem, type DwfRunSessionListItem
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_projection.rs [skeleton]: artifactsOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-elapsed.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_elapsed.rs [skeleton]: runLineageActiveMs
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: type CompiledHole
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-label.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_label.rs [skeleton]: resolveDynamicWorkflowRunLabel
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch_anchor.rs [skeleton]: readRunModelBindings, readRunScriptPath, readRunSubagentModel
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lineage.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_lineage.rs [skeleton]: lineageFields, supersededByOf
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts -> crates/zc-bootstrap/src/app/workflow_driver_quiescence.rs [skeleton]: type ActorSessionQuiescence
- apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts -> crates/zc-bootstrap/src/app/workflow_run_control.rs [skeleton]: type WorkflowRunControl
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_hole_port.rs [ported]: type DynamicWorkflowRunHole
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: DYNAMIC_WORKFLOW_SNAPSHOT_MAX_REPORTS, DYNAMIC_WORKFLOW_SNAPSHOT_MAX_REPORT_BYTES, boundDynamicWorkflowRunEventPayload, type DynamicWorkflowRunError, type DynamicWorkflowRunLogEntry, type DynamicWorkflowRunPendingQuestion, type DynamicWorkflowRunSessionSummary, type DynamicWorkflowRunSnapshot, type DynamicWorkflowRunStopReason, type DynamicWorkflowRunSummary
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-state.ts ->  [ported]: type RunSettlement
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: type WorkflowErrorCode, type WorkflowErrorJson
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunRecord, type RunStatus, type RunStopReason, type StoredEvent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-artifacts-projection.test.ts, 415, 16
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-launch-anchor.test.ts, 124, 7
- apps/zcode-cli/packages/bootstrap/tests/workflow-run-control.test.ts, 122, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts

(a) 309 lines; ledger id 1361; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs (skeleton)

(b) exports (kind name line):
- interface CompiledHole 40
- function compiledHolesOf 51
- function openHoleIndexes 66
- function readRunHoleEvents 86
- function phaseNamesFromEvents 94
- interface ProjectRunHolesInput 103
- function projectRunHoles 124
- function coldCompiledHoles 168
- function runHolesOf 186
- function mapFillDiagnostics 232
- function unboundFillModelDiagnostics 283

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: type RunRegistryEntry
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_hole_port.rs [ported]: type DynamicWorkflowRunFillHoleDiagnostic, type DynamicWorkflowRunHole
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/actor-models.ts ->  [ported]: MODEL_UNRESOLVED_CODE, type ModelReference
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/sites.ts ->  [ported]: collectSites, type SiteTable
- apps/zcode-cli/packages/dynamic-workflow/src/compiler/compile.ts ->  [ported]: createWorkflowProgram, type CompileDiagnostic
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-holes.ts ->  [ported]: type OpenHole
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunEvent, type StoredEvent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-holes.test.ts, 250, 13

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-import.ts

(a) 620 lines; ledger id 1574; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_import.rs (skeleton)

(b) exports (kind name line):
- function preflightAmendImport 131
- interface AmendImportOptions 180
- function buildImportedCache 209
- function rebuildImportedCacheForResume 604

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: TERMINAL_RUN_STATUSES
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts -> crates/zc-bootstrap/src/app/workflow_actor_transcript.rs [skeleton]: type ActorTranscriptStore
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ImportedActorCandidate, type ImportedAskEntry, type ImportedInFlightAsk, type ImportedRunCache, type ImportedWorldEntry
- apps/zcode-cli/packages/dynamic-workflow/src/engine/journal-read-types.ts ->  [ported]: type ListActorsOptions, type ListNodesOptions
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRecord, type NodeKind, type NodeRecord, type RunRecord

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-import.test.ts, 828, 39
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lifecycle.ts

(a) 226 lines; ledger id 1358; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_lifecycle.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowRunSettledNotice 20
- function createRunServiceLifecycle 66

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: TERMINAL_RUN_STATUSES, type RunRegistryEntry
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-state.ts ->  [ported]: type RunSettlement
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- clock 2: new Date() 2

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-reconcile.ts

(a) 108 lines; ledger id 1354; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_reconcile.rs (skeleton)

(b) exports (kind name line):
- function reconcileOrphanRuns 60

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: supportsNonTerminalRunQuery
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: INTERRUPTED_FAILURE_CODE, TERMINAL_RUN_STATUSES
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: type WorkflowErrorJson
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunRecord

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-retune.ts

(a) 65 lines; ledger id 1359; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_retune.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowRunRetuneContext 25
- function retuneRunConcurrency 32

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: type RunRegistryEntry
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: normalizeRunConcurrency
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-retune.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_retune_port.rs [ported]: type DynamicWorkflowRunRetuneRequest, type DynamicWorkflowRunRetuneResult
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/workflow-run-control.test.ts, 122, 5

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster.ts

(a) 165 lines; ledger id 1573; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_roster.rs (skeleton)

(b) exports (kind name line):
- interface WorkflowRunRosterInput 38
- interface WorkflowRunRoster 66
- function buildWorkflowRunRoster 73

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: TERMINAL_RUN_STATUSES
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_events.rs [skeleton]: indexRosterEvents, instanceKey, type RosterEventIndex
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-phases.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_phases.rs [skeleton]: buildPhaseViews
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-subagents.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster_subagents.rs [skeleton]: NODE_ROW_RUNNING, buildSubagentViews
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-roster.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_roster_port.rs [ported]: type DynamicWorkflowRunHealth, type DynamicWorkflowRunPhaseView, type DynamicWorkflowRunSubagentView
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunLifecycleStatus, type DynamicWorkflowRunPendingQuestion
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRecord, type NodeRecord, type StoredEvent
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: type WorkflowRunState

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-roster.test.ts, 799, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts

(a) 227 lines; ledger id 1567; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_progress_payload.rs (skeleton)

(b) exports (kind name line):
- function toProtocolEvent 34
- function toProgressPayload 58

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: isResumableSettlement
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts -> crates/zc-bootstrap/src/app/workflow_driver_helpers.rs [skeleton]: mintActorSessionId
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type DynamicWorkflowRunProgressPayload
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: boundDynamicWorkflowRunEventPayload, type DynamicWorkflowRunEvent
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRef, type RunEvent

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-replay.test.ts, 453, 11
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-roster.test.ts, 799, 19
- apps/zcode-cli/packages/bootstrap/tests/workflow-escalation.test.ts, 488, 19

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-replay.ts

(a) 178 lines; ledger id 1350; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_replay.rs (skeleton)

(b) exports (kind name line):
- function replayRunProgress 47
- constant COLD_REPLAY_EVENT_READ 70
- function replayRunProgressFromEvents 85

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_codecs.rs [ported]: type DwfRunSessionListItem
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: coldCompiledHoles
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: TERMINAL_RUN_STATUSES
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_progress_payload.rs [skeleton]: toProgressPayload
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type DynamicWorkflowRunProgressPayload
- apps/zcode-cli/packages/dynamic-workflow/src/engine/journal-read-types.ts ->  [ported]: type ListEventsOptions
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort, type RunEvent, type StoredEvent
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: WORKFLOW_RUNS_LIMITS

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-replay.test.ts, 453, 11
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-introspection.ts

(a) 327 lines; ledger id 1353; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_introspection.rs (skeleton)

(b) exports (kind name line):
- function createRunIntrospectionMethods 74

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_projection.rs [skeleton]: artifactsOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: runHolesOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: type DynamicWorkflowIntrospectableJournal
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch_anchor.rs [skeleton]: readRunModelBindings, readRunScriptPath, readRunSubagentModel
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: TERMINAL_RUN_STATUSES, journalRunSummary, registryRunSummary, runConcurrencyField, runModelBindingsField, runScriptPathField, runSubagentModelField, terminalErrorField, terminalResultField, toLogTailEntry, type RunRegistryEntry
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-replay.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_replay.rs [skeleton]: COLD_REPLAY_EVENT_READ, replayRunProgressFromEvents
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_roster.rs [skeleton]: buildWorkflowRunRoster
- apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts -> crates/zc-bootstrap/src/app/workflow_escalation_registry.rs [skeleton]: type WorkflowEscalationRegistry
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_hole_port.rs [ported]: type DynamicWorkflowRunHole
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunDetail, type DynamicWorkflowRunLifecycleStatus, type DynamicWorkflowRunListItem, type DynamicWorkflowRunListQuery, type DynamicWorkflowRunListResult, type DynamicWorkflowRunPendingQuestion, type DynamicWorkflowRunPort
- apps/zcode-cli/packages/dynamic-workflow/src/engine/journal-read-types.ts ->  [ported]: NON_REPORT_NODE_KINDS
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type JournalStorePort
- packages/shared/src/zcode-protocol-v4/workflow-runs-reducer.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs_reducer.rs [ported]: reduceWorkflowRunsState
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: type WorkflowRunsState

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-report-reads.test.ts, 520, 5

(e) what it does to the world (calls):
- clock 2: Date.now 2

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts

(a) 619 lines; ledger id 1348; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_launch.rs (skeleton)

(b) exports (kind name line):
- interface CompiledDynamicWorkflowScript 61
- function launchDynamicWorkflowRun 159
- function dynamicWorkflowChildSpawn 440
- function journalActorResolvedModel 570
- function pinnedActorModel 612
- function toProgressPayload 55; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts
- function toProtocolEvent 55; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: type CompiledHole
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch_anchor.rs [skeleton]: readRunLaunchAnchor, readRunModelBindings, readRunSubagentModel, readRunSubagentPermissionMode, type RunLaunch
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_progress_payload.rs [skeleton]: toProgressPayload, toProtocolEvent
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-sequence-capture.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_sequence_capture.rs [skeleton]: createJournalSequenceCapture
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs [skeleton]: type DynamicWorkflowRunServiceDeps
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-model.ts -> crates/zc-bootstrap/src/app/workflow_actor_model.rs [skeleton]: resolveActorPersonaModel
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: resolveWorkflowDefaultConcurrency
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts -> crates/zc-bootstrap/src/app/workflow_driver_quiescence.rs [skeleton]: type ActorSessionQuiescence
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver.ts -> crates/zc-bootstrap/src/app/workflow_driver.rs [skeleton]: createAgentRuntimeWorkflowDriver
- apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts -> crates/zc-bootstrap/src/app/workflow_escalation_registry.rs [skeleton]: type WorkflowEscalationRegistry
- apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts -> crates/zc-bootstrap/src/app/workflow_run_control.rs [skeleton]: runBoundTarget, type WorkflowRunControl
- apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts -> crates/zc-bootstrap/src/app/workflow_seat_gate.rs [skeleton]: createWorkflowRunSeatGate
- apps/zcode-cli/packages/contracts/src/errors/index.ts -> crates/zc-contracts/src/errors/index.rs [ported]: CoreErrorType
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/plugins/index.ts -> crates/zc-contracts/src/plugins/index.rs [ported]: ZCODE_DWF_CHILD_COMMAND
- apps/zcode-cli/packages/contracts/src/workflow/script.ts -> crates/zc-contracts/src/workflow/script.rs [ported]: type CreateSessionTaskLinkInput
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow-runtime/src/harness.ts ->  [ported]: runWorkflowScript
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-state.ts ->  [ported]: type RunSettlement
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ImportedRunCache
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: refToString, type ActorRef, type AskSpec, type Caps, type JournalStorePort, type ValidateFn
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: type ActorSubmitProfile
- apps/zcode-cli/packages/dynamic-workflow/src/schema/types.ts ->  [ported]: type JsonSchema
- apps/zcode-cli/packages/dynamic-workflow/src/schema/validate.ts ->  [ported]: validate
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: parseModelPickerValue, type ModelSelection
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-child-spawn.test.ts, 29, 3
- apps/zcode-cli/packages/bootstrap/tests/workflow-actor-model.test.ts, 327, 23

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-compile.ts

(a) 131 lines; ledger id 1575; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_compile.rs (skeleton)

(b) exports (kind name line):
- function compileOnce 36
- function boundedResumeDiagnostics 44
- function compileProgram 60

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: compiledHolesOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch.rs [skeleton]: type CompiledDynamicWorkflowScript
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/flow-graph.ts ->  [ported]: projectControlFlow
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/graph.ts ->  [ported]: projectSiteGraph
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/interpret.ts ->  [ported]: interpret
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/site-phases.ts ->  [ported]: collectPhaseNames, collectSitePhases
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/sites.ts ->  [ported]: collectSites, type SiteTable
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/world-run.ts ->  [ported]: collectWorldRunCommands
- apps/zcode-cli/packages/dynamic-workflow/src/compiler/compile.ts ->  [ported]: createWorkflowProgram, type CompileDiagnostic, type WorkflowProgram
- apps/zcode-cli/packages/dynamic-workflow/src/lowering/lower.ts ->  [ported]: lowerWorkflow
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: deriveActorSubmitProfiles
- apps/zcode-cli/packages/dynamic-workflow/src/schema/synthesize.ts ->  [ported]: buildAskSpecs, synthesizeAskSchemas
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-snippet-service.ts

(a) 244 lines; ledger id 1016; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_snippet_service.rs (skeleton)

(b) exports (kind name line):
- function createDynamicWorkflowSnippetService 68

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch.rs [skeleton]: dynamicWorkflowChildSpawn
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: resolveWorkflowDefaultConcurrency
- apps/zcode-cli/packages/bootstrap/src/app/workflow-world-read.ts -> crates/zc-bootstrap/src/app/workflow_world_read.rs [skeleton]: executeWorldRead, type WorldReadDeps
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-snippet.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_snippet_port.rs [ported]: type DynamicWorkflowSnippetEvalOptions, type DynamicWorkflowSnippetEvalRequest, type DynamicWorkflowSnippetEvalResult, type DynamicWorkflowSnippetPort
- apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts -> crates/zc-contracts/src/interfaces/execution_port.rs [ported]: type ExecutionPort
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/dynamic-workflow-runtime/src/harness.ts ->  [ported]: runWorkflowScript
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/sites.ts ->  [ported]: collectSites
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/world-run.ts ->  [ported]: collectWorldRunCommands
- apps/zcode-cli/packages/dynamic-workflow/src/compiler/compile.ts ->  [ported]: collectDiagnostics, createWorkflowProgram
- apps/zcode-cli/packages/dynamic-workflow/src/engine/errors.ts ->  [ported]: WorkflowError
- apps/zcode-cli/packages/dynamic-workflow/src/engine/journal-memory.ts ->  [ported]: InMemoryJournalStore
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type Caps, type RunEvent, type ValidateFn, type WorkflowDriver
- apps/zcode-cli/packages/dynamic-workflow/src/facade/dts.ts ->  [ported]: SNIPPET_FACADE_DTS
- apps/zcode-cli/packages/dynamic-workflow/src/lowering/lower.ts ->  [ported]: lowerWorkflow
- apps/zcode-cli/packages/dynamic-workflow/src/schema/synthesize.ts ->  [ported]: buildAskSpecs
- apps/zcode-cli/packages/dynamic-workflow/src/schema/types.ts ->  [ported]: type JsonSchema
- apps/zcode-cli/packages/dynamic-workflow/src/schema/validate.ts ->  [ported]: validate
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-snippet-service.test.ts, 240, 11

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-fill.ts

(a) 324 lines; ledger id 1360; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_fill.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowRunFillContext 47
- function fillDynamicWorkflowHole 65

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-compile.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_compile.rs [skeleton]: compileProgram
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: mapFillDiagnostics, unboundFillModelDiagnostics
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: type RunRegistryEntry
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs [skeleton]: type DynamicWorkflowRunServiceDeps
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_hole_port.rs [ported]: type DynamicWorkflowRunFillHoleRequest, type FillWorkflowHoleResult
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/analyze.ts ->  [ported]: analyzeWorkflowScript
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/flow-graph.ts ->  [ported]: projectControlFlow
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/hole-splice.ts ->  [ported]: checkSiteStability, spliceHoleBody
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/interpret.ts ->  [ported]: interpret
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/site-phases.ts ->  [ported]: collectPhaseNames
- apps/zcode-cli/packages/dynamic-workflow/src/analysis/sites.ts ->  [ported]: collectSites, type SiteTable
- apps/zcode-cli/packages/dynamic-workflow/src/compiler/compile.ts ->  [ported]: createWorkflowProgram, type WorkflowProgram
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: rm, writeFile

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: rm 1, writeFile 1

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts

(a) 713 lines; ledger id 1014; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowActorRuntimeInput 146
- interface DynamicWorkflowRunServiceDeps 199
- function createDynamicWorkflowRunService 338
- function isDynamicWorkflowTaskLinkStore 304; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts
- function resolveDynamicWorkflowJournalStore 304; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts
- function supportsRunIntrospection 304; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts
- interface DynamicWorkflowTaskLinkStore 304; passed on from apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts

(c) leans on:
- apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/dwf-journal-codecs.ts -> crates/zc-adapters/src/storage/session_store/repositories/dwf_journal_codecs.rs [ported]: type DwfRunSessionListItem
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_projection.rs [skeleton]: artifactsOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-queries.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_queries.rs [skeleton]: listArtifactItemsFrom
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-read.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_artifact_read.rs [skeleton]: readWorkflowArtifactBytes
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-fill.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_fill.rs [skeleton]: fillDynamicWorkflowHole
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: runHolesOf
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-introspection.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_introspection.rs [skeleton]: createRunIntrospectionMethods
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_journal.rs [skeleton]: isDynamicWorkflowTaskLinkStore, pageByCountOnly, resolveDynamicWorkflowJournalStore, supportsEventPages, supportsRunEnumeration, supportsRunIntrospection, type DynamicWorkflowTaskLinkStore
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lifecycle.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_lifecycle.rs [skeleton]: createRunServiceLifecycle, type DynamicWorkflowRunSettledNotice
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: settleOrAbort, snapshotOf, toSessionSummary, type RunRegistryEntry
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_progress_payload.rs [skeleton]: toProtocolEvent
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-reconcile.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_reconcile.rs [skeleton]: reconcileOrphanRuns
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-replay.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_replay.rs [skeleton]: replayRunProgress
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-retune.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_retune.rs [skeleton]: retuneRunConcurrency
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-submit.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_submit.rs [skeleton]: amendDynamicWorkflowRun, resumeDynamicWorkflowRun, submitDynamicWorkflowRun, type DynamicWorkflowRunEntryContext
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-workspace.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_workspace.rs [skeleton]: listWorkspaceNodesFrom, readWorkspaceNodeResultFrom
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts -> crates/zc-bootstrap/src/app/workflow_actor_permission.rs [skeleton]: type WorkflowSubagentPermissionMode
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts -> crates/zc-bootstrap/src/app/workflow_actor_transcript.rs [skeleton]: type ActorTranscriptStore
- apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts -> crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs [skeleton]: type WorkflowConcurrencyPort
- apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts -> crates/zc-bootstrap/src/app/workflow_default_concurrency.rs [skeleton]: normalizeRunConcurrency, resolveWorkflowDefaultConcurrency
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts -> crates/zc-bootstrap/src/app/workflow_driver_types.rs [skeleton]: type AgentRuntimeWorkflowDriverDeps
- apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts -> crates/zc-bootstrap/src/app/workflow_escalation_registry.rs [skeleton]: createWorkflowEscalationRegistry, type WorkflowEscalationRegistry
- apps/zcode-cli/packages/contracts/src/events/session.events.ts -> crates/zc-contracts/src/events/session_events.rs [ported]: type DynamicWorkflowRunProgressPayload
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-hole.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_hole_port.rs [ported]: type DynamicWorkflowRunFillHoleRequest, type FillWorkflowHoleResult
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-retune.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_retune_port.rs [ported]: type DynamicWorkflowRunRetuneRequest, type DynamicWorkflowRunRetuneResult
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run-workspace.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_workspace_port.rs [ported]: type DynamicWorkflowRunWorkspaceNode, type DynamicWorkflowRunWorkspaceNodeResult, type DynamicWorkflowRunWorkspaceNodeResultQuery
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowResolveQuestionResult, type DynamicWorkflowRunAmendRequest, type DynamicWorkflowRunAmendResult, type DynamicWorkflowRunArtifact, type DynamicWorkflowRunArtifactBytes, type DynamicWorkflowRunArtifactItemPage, type DynamicWorkflowRunArtifactItemsResult, type DynamicWorkflowRunCancelInitiator, type DynamicWorkflowRunEventPage, type DynamicWorkflowRunEventsResult, type DynamicWorkflowRunPort, type DynamicWorkflowRunResumeResult, type DynamicWorkflowRunSessionSummary, type DynamicWorkflowRunSnapshot, type DynamicWorkflowRunSubmitRequest, type DynamicWorkflowRunSubmitResult
- apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts -> crates/zc-contracts/src/interfaces/execution_port.rs [ported]: type ExecutionPort
- apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts -> crates/zc-contracts/src/interfaces/file_system_port.rs [ported]: type FileSystemPort
- apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts -> crates/zc-contracts/src/interfaces/session_port.rs [ported]: type CollaborationMode
- apps/zcode-cli/packages/contracts/src/interfaces/shared.ts -> crates/zc-contracts/src/interfaces/shared.rs [ported]: type SessionId
- apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts -> crates/zc-contracts/src/interfaces/tool_artifact_store_port.rs [ported]: type ToolArtifactStorePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-escalate.port.ts -> crates/zc-contracts/src/interfaces/workflow_escalate_port.rs [ported]: type WorkflowEscalatePort
- apps/zcode-cli/packages/contracts/src/interfaces/workflow-submit.port.ts -> crates/zc-contracts/src/interfaces/workflow_submit_port.rs [ported]: type WorkflowSubmitPort
- apps/zcode-cli/packages/contracts/src/logging/logger.ts -> crates/zc-contracts/src/logging/logger.rs [ported]: type Logger
- apps/zcode-cli/packages/contracts/src/model/index.ts -> crates/zc-contracts/src/model/index.rs [ported]: type ModelRequestAdmission
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/core/src/runtime/agent-runtime.ts -> crates/zc-core/src/runtime/agent_runtime.rs [ported]: type AgentRuntime
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type ActorRef, type Caps, type JournalStorePort, type PersonaSpec
- apps/zcode-cli/packages/dynamic-workflow/src/schema/actor-submit-profiles.ts ->  [ported]: type ActorSubmitProfile
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: type ModelSelection
- packages/shared/src/zcode-protocol-v4/transport.ts -> crates/zc-shared/src/zcode_protocol_v4/transport.rs [ported]: WORKFLOW_RUN_EVENTS_PAGE_LIMITS
- packages/shared/src/zcode-protocol-v4/workflow-runs.ts -> crates/zc-shared/src/zcode_protocol_v4/workflow_runs.rs [ported]: WORKFLOW_RUNS_LIMITS

(d) tests that import it (path, lines, cases):
- apps/zcode-cli/packages/bootstrap/tests/dynamic-workflow-run-service.test.ts, 8957, 236

(e) what it does to the world (calls):
- none counted

## apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-submit.ts

(a) 602 lines; ledger id 1355; Rust file crates/zc-bootstrap/src/app/dynamic_workflow_run_submit.rs (skeleton)

(b) exports (kind name line):
- interface DynamicWorkflowRunEntryContext 63
- function submitDynamicWorkflowRun 80
- function amendDynamicWorkflowRun 122
- function resumeDynamicWorkflowRun 424

(c) leans on:
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-import.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_import.rs [skeleton]: buildImportedCache, preflightAmendImport, rebuildImportedCacheForResume
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-compile.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_compile.rs [skeleton]: boundedResumeDiagnostics, compileOnce, compileProgram
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_holes.rs [skeleton]: openHoleIndexes, phaseNamesFromEvents, readRunHoleEvents
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch_anchor.rs [skeleton]: readRunLaunchAnchor, readRunModelBindings, readRunScriptPath, readRunSubagentModel, resolveLaunchAnchor, type RunLaunch
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_launch.rs [skeleton]: launchDynamicWorkflowRun
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_observation.rs [skeleton]: isResumableRecord, type RunRegistryEntry
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts -> crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs [skeleton]: type DynamicWorkflowRunServiceDeps
- apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts -> crates/zc-bootstrap/src/app/workflow_actor_permission.rs [skeleton]: workflowSubagentPermissionModeField
- apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts -> crates/zc-bootstrap/src/app/workflow_escalation_registry.rs [skeleton]: type WorkflowEscalationRegistry
- apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts -> crates/zc-bootstrap/src/app/workflow_run_control.rs [skeleton]: createWorkflowRunControl
- apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts -> crates/zc-contracts/src/interfaces/dynamic_workflow_run_port.rs [ported]: type DynamicWorkflowRunAmendRequest, type DynamicWorkflowRunAmendResult, type DynamicWorkflowRunResumeResult, type DynamicWorkflowRunSubmitRequest, type DynamicWorkflowRunSubmitResult
- apps/zcode-cli/packages/contracts/src/tracing/tracer.ts -> crates/zc-contracts/src/tracing/tracer.rs [ported]: type TraceContext
- apps/zcode-cli/packages/dynamic-workflow/src/compiler/compile.ts ->  [ported]: collectDiagnostics, createWorkflowProgram
- apps/zcode-cli/packages/dynamic-workflow/src/engine/engine-state.ts ->  [ported]: type RunSettlement
- apps/zcode-cli/packages/dynamic-workflow/src/engine/imported-cache-types.ts ->  [ported]: type ImportedRunCache
- apps/zcode-cli/packages/dynamic-workflow/src/engine/types.ts ->  [ported]: type Caps
- packages/shared/src/model-selection.ts -> crates/zc-shared/src/model_selection.rs [ported]: formatModelPickerValue, type ModelSelection
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 2: process.cwd 2
- clock 2: new Date() 2
