# Port sheet: task-facts (file layers 0 to 1)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 287 (service-order.tsv gives the node 287 lines); files of the node in no ledger row: 0.
- MISSING TODAY: nothing.
- Lines of files that wait on neither (through this directory's own files too): 287.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/task-facts/contract.ts (file layer 0)
2. packages/services/src/task-facts/module.ts (file layer 0)
3. packages/services/src/task-facts/index.ts (file layer 1)
4. packages/services/src/task-facts/repairSubagentTaskIndex.ts (file layer 1)
5. packages/services/src/task-facts/contract.example.ts (file layer 1)

## packages/services/src/task-facts/contract.ts

(a) 65 lines; ledger id 1848; Rust file crates/zc-services/src/task_facts/contract.rs (skeleton)

(b) exports (kind name line):
- interface TaskWorkspace 4
- interface TaskFactTarget 8
- type TaskFactMutation 11
- interface CliTaskFacts 12
- interface TaskFactStore 20
- interface TaskFactSource 29
- interface TaskFactChange 33
- interface TaskFactsContract 38
- interface SubagentIndexRepair 51

(c) leans on:
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: type SessionSummary, type SessionsIndexReconcileResult
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: type ZCodeWorkspaceTaskListChanged

(d) tests that import it (path, lines, cases):
- packages/services/src/task-facts/contract.test.ts, 132, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-facts/contract.example.ts

(a) 5 lines; ledger id 1847; Rust file crates/zc-services/src/task_facts/contract_example.rs (skeleton)

(b) exports (kind name line):
- function renameTaskExample 3

(c) leans on:
- packages/services/src/task-facts/contract.ts -> crates/zc-services/src/task_facts/contract.rs [skeleton]: type TaskFactTarget, type TaskFactsContract

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-facts/index.ts

(a) 168 lines; ledger id 1849; Rust file crates/zc-services/src/task_facts/index.rs (skeleton)

(b) exports (kind name line):
- function createTaskFacts 24
- interface TaskFactsContract 16; passed on from packages/services/src/task-facts/contract.ts
- interface TaskFactStore 16; passed on from packages/services/src/task-facts/contract.ts
- interface TaskFactSource 16; passed on from packages/services/src/task-facts/contract.ts
- interface TaskFactTarget 16; passed on from packages/services/src/task-facts/contract.ts
- type TaskFactMutation 16; passed on from packages/services/src/task-facts/contract.ts

(c) leans on:
- packages/services/src/task-facts/contract.ts -> crates/zc-services/src/task_facts/contract.rs [skeleton]: type TaskFactChange, type TaskFactMutation, type TaskFactSource, type TaskFactStore, type TaskFactTarget, type TaskFactsContract, type TaskWorkspace
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-agent-policy.ts -> crates/zc-shared/src/zcode_agent_policy.rs [ported]: ZCODE_AGENT_PROVIDER
- packages/shared/src/zcode-protocol-v4/sessions-index.ts -> crates/zc-shared/src/zcode_protocol_v4/sessions_index.rs [ported]: type SessionsIndexReconcileResult
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta
- packages/shared/src/zcode-task-types.ts -> crates/zc-shared/src/zcode_task_types.rs [ported]: generateTraceId

(d) tests that import it (path, lines, cases):
- packages/services/src/task-facts/contract.test.ts, 132, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-facts/module.ts

(a) 10 lines; ledger id 1850; Rust file crates/zc-services/src/task_facts/module.rs (skeleton)

(b) exports (kind name line):
- constant taskFactsModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/task-facts/repairSubagentTaskIndex.ts

(a) 39 lines; ledger id 1851; Rust file crates/zc-services/src/task_facts/repair_subagent_task_index.rs (skeleton)

(b) exports (kind name line):
- function repairSubagentTaskIndex 8

(c) leans on:
- packages/services/src/task-facts/contract.ts -> crates/zc-services/src/task_facts/contract.rs [skeleton]: type SubagentIndexRepair
- packages/shared/src/task-realtime-core.ts -> crates/zc-shared/src/task_realtime_core.rs [ported]: resolveWorkspaceKey
- packages/shared/src/zcode-protocol-legacy-types.ts -> crates/zc-shared/src/zcode_protocol_legacy_types.rs [ported]: isAuxiliarySessionKind

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
