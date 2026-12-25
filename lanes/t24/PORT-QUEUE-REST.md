# The port queue of the rest of the ledger (outside zc-services)

Written by lanes/t24/tools/queue_rest.c (command in lanes/t24/STATUS.md). The queue: lanes/t24/PORT-QUEUE-REST.tsv. State of the port taken once per run, at commit 6fde1c8 (working tree). Paths of the original are relative to its root.

- Ledger rows with a Rust file: 2115; skeletons (Rust file of at most one line): 654, 165275 lines (newline count of the original; 165275 by the ledger's column 5). Of them zc-services: 416; rows of this queue: 238, 61071 lines (61071 by column 5). Rows whose Rust file is absent: 0; skeleton rows with no file of the original: 0.
- READY (waits on nothing, not WALL): 73 files, 9534 lines. WALL (crates/zc-cli/src/tui_*, not portable until the owner decides, never READY): 15 files, 1519 lines.
- Order: crate, ledger layer (column 8), number of skeletons of the same crate that import the file (most first), path.
- Waits: (1) skeletons of the same crate, (2) skeletons of zc-services and of other crates, (3) files in no ledger row, (4) outside modules NONE FOUND or PARTLY (lanes/t24/replacements.tsv, verdicts by NAMES, run 4). Found by this tool's resolver (imports followed through re-exports to the declaring file). Type imports count and are marked (type). A PARTLY module blocks every importer.
- Rows that are not READY and whose every wait is a type import: 24; of them waiting on type-only modules alone: 0.
- NOT JUDGED (modules that replacements.tsv and externals.tsv do not hold; they count as NO wait): 8 modules, imported by 7 rows: @modelcontextprotocol/server 1, diff 1, meriyah 1, node:console 1, node:sea 2, node:vm 1, node:worker_threads 1, playwright-core 1. A READY row that imports one of these still needs a stand-in judged.
- READY rows that import a NOT JUDGED module: 3, 550 lines.
- Rows that import a ledger file with no Rust file (class JS, stays JavaScript; not counted as a wait): 48.
- Control: 554 waits in all rows; 0 of them have no import line found by the second pass (lanes/t24/work/waits-without-line.tsv).

| waits on (WALL files left out) | files | their lines |
|---|---|---|
| (1) a skeleton of the same crate | 129 | 46289 |
| (2a) a skeleton of zc-services | 0 | 0 |
| (2b) a skeleton of another crate | 0 | 0 |
| (3) a file with no ledger row | 0 | 0 |
| (4) a module NONE FOUND or PARTLY | 39 | 11010 |

## By crate and directory

| crate | directory | skeletons | lines | READY | READY lines | WALL | WALL lines |
|---|---|---|---|---|---|---|---|
| zc-adapters | model | 4 | 260 | 4 | 260 | 0 | 0 |
| zc-adapters | (top) | 1 | 20 | 0 | 0 | 0 | 0 |
| zc-adapters | tools | 1 | 4 | 1 | 4 | 0 | 0 |
| zc-adapters | provider | 1 | 2 | 1 | 2 | 0 | 0 |
| zc-adapters | ALL | 7 | 286 | 6 | 266 | 0 | 0 |
| zc-bootstrap | zcode-protocol-v4 | 33 | 18646 | 21 | 3468 | 0 | 0 |
| zc-bootstrap | app | 66 | 15493 | 20 | 2909 | 0 | 0 |
| zc-bootstrap | zcode-protocol | 50 | 14062 | 12 | 1330 | 0 | 0 |
| zc-bootstrap | zcode-protocol-v4/commands | 20 | 4250 | 1 | 119 | 0 | 0 |
| zc-bootstrap | zcode-protocol/mcp-ui | 13 | 2013 | 1 | 119 | 0 | 0 |
| zc-bootstrap | (top) | 11 | 1455 | 3 | 129 | 0 | 0 |
| zc-bootstrap | session-execution | 4 | 88 | 1 | 21 | 0 | 0 |
| zc-bootstrap | ALL | 197 | 56007 | 59 | 8095 | 0 | 0 |
| zc-cli | (top) | 26 | 2954 | 4 | 341 | 15 | 1519 |
| zc-cli | internal-search | 1 | 338 | 0 | 0 | 0 | 0 |
| zc-cli | command-center | 1 | 159 | 0 | 0 | 0 | 0 |
| zc-cli | ALL | 28 | 3451 | 4 | 341 | 15 | 1519 |
| zc-core | tool | 1 | 279 | 1 | 279 | 0 | 0 |
| zc-core | telemetry | 1 | 256 | 1 | 256 | 0 | 0 |
| zc-core | repl | 1 | 225 | 1 | 225 | 0 | 0 |
| zc-core | browser-client | 1 | 72 | 1 | 72 | 0 | 0 |
| zc-core | ALL | 4 | 832 | 4 | 832 | 0 | 0 |
| zc-node-repl-host | (top) | 2 | 495 | 0 | 0 | 0 | 0 |
| zc-node-repl-host | ALL | 2 | 495 | 0 | 0 | 0 | 0 |

## What unblocks the most lines: the ten heaviest waits of each group

Ranked by the lines of the rows that wait on it DIRECTLY. ALONE: the row waits on nothing else. WALL files are left out.

### zc-adapters

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/adapters/src/provider/index.ts | same-crate skeleton | 1 | 20 | 0 | 0 |
| apps/zcode-cli/packages/adapters/src/tools/index.ts | same-crate skeleton | 1 | 20 | 0 | 0 |

### zc-bootstrap

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts | same-crate skeleton | 35 | 12495 | 16 | 2015 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts | same-crate skeleton | 3 | 10255 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts | same-crate skeleton | 7 | 9692 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts | same-crate skeleton | 3 | 8413 | 1 | 299 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts | same-crate skeleton | 3 | 7441 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts | same-crate skeleton | 2 | 6730 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts | same-crate skeleton | 3 | 6376 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts | same-crate skeleton | 2 | 6363 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts | same-crate skeleton | 7 | 6026 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts | same-crate skeleton | 18 | 5938 | 2 | 218 |

### zc-bootstrap, directory zcode-protocol-v4

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts | same-crate skeleton | 2 | 8114 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts | same-crate skeleton | 2 | 8114 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts | same-crate skeleton | 4 | 7036 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts | same-crate skeleton | 1 | 5918 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts | same-crate skeleton | 1 | 5918 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts | same-crate skeleton | 1 | 5918 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts | same-crate skeleton | 1 | 5918 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts | same-crate skeleton | 1 | 5918 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts | same-crate skeleton | 4 | 5389 | 1 | 363 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-publisher.ts | same-crate skeleton | 2 | 3495 | 1 | 66 |

### zc-bootstrap, directory app

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts | same-crate skeleton | 12 | 3864 | 2 | 535 |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts | same-crate skeleton | 8 | 3560 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts | same-crate skeleton | 5 | 2526 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-default-concurrency.ts | same-crate skeleton | 6 | 2523 | 1 | 468 |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts | same-crate skeleton | 9 | 2417 | 1 | 73 |
| node:path | module | 6 | 2249 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch-anchor.ts | same-crate skeleton | 4 | 2214 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts | same-crate skeleton | 4 | 2147 | 0 | 0 |
| node:crypto | module | 6 | 2113 | 1 | 327 |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-run-control.ts | same-crate skeleton | 3 | 1887 | 0 | 0 |

### zc-bootstrap, directory zcode-protocol

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts | same-crate skeleton | 29 | 11643 | 15 | 1916 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace-model-runtime.ts | same-crate skeleton | 3 | 7441 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts | same-crate skeleton | 3 | 6376 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts | same-crate skeleton | 2 | 6363 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/browser-control-broker.ts | same-crate skeleton | 2 | 5300 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/dynamic-workflow-policy.ts | same-crate skeleton | 2 | 5300 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/interaction-broker.ts | same-crate skeleton | 2 | 5300 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts | same-crate skeleton | 2 | 5300 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-debug.ts | same-crate skeleton | 2 | 5300 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts | same-crate skeleton | 2 | 4394 | 0 | 0 |

### zc-bootstrap, directory zcode-protocol-v4/commands

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/types.ts | same-crate skeleton | 16 | 3608 | 2 | 218 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/record-access.ts | same-crate skeleton | 12 | 2831 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-admission.ts | same-crate skeleton | 6 | 2134 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts | same-crate skeleton | 6 | 1804 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/prompt-turn.ts | same-crate skeleton | 6 | 1718 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts | same-crate skeleton | 5 | 1634 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts | same-crate skeleton | 5 | 1260 | 1 | 166 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/v4-gateway.ts | same-crate skeleton | 3 | 1074 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts | same-crate skeleton | 3 | 995 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts | same-crate skeleton | 2 | 871 | 0 | 0 |

### zc-bootstrap, directory zcode-protocol/mcp-ui

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts | same-crate skeleton | 6 | 1039 | 2 | 189 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts | same-crate skeleton | 5 | 938 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts | same-crate skeleton | 6 | 852 | 1 | 99 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts | same-crate skeleton | 5 | 753 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts | same-crate skeleton | 3 | 530 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts | same-crate skeleton | 3 | 530 | 0 | 0 |
| node:crypto | module | 2 | 490 | 1 | 151 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsContract.ts | same-crate skeleton | 2 | 371 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts | same-crate skeleton | 2 | 364 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appTools.ts | same-crate skeleton | 1 | 166 | 0 | 0 |

### zc-bootstrap, directory (top)

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/app/standalone-account-provider-runtime.ts | same-crate skeleton | 2 | 391 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/auth-login-contract.ts | same-crate skeleton | 2 | 391 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/process-resource-sampler.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/ai-sdk-warning-logger.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/official-mcp-auth-port.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/resource-sampler.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/runtime-cleanup.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/startup-resource.ts | same-crate skeleton | 1 | 367 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/storage-startup.ts | same-crate skeleton | 1 | 367 | 0 | 0 |

### zc-bootstrap, directory session-execution

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/session-execution/contract.ts | same-crate skeleton | 3 | 67 | 2 | 61 |
| apps/zcode-cli/packages/bootstrap/src/session-execution/model-context.ts | same-crate skeleton | 1 | 6 | 0 | 0 |
| apps/zcode-cli/packages/bootstrap/src/session-execution/residency-lease.ts | same-crate skeleton | 1 | 6 | 0 | 0 |

### zc-cli

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| node:path | module | 5 | 862 | 0 | 0 |
| node:crypto | module | 4 | 717 | 2 | 290 |
| node:fs/promises | module | 3 | 684 | 0 | 0 |
| node:os | module | 3 | 684 | 0 | 0 |
| node:child_process | module | 2 | 595 | 1 | 338 |
| node:fs | module | 2 | 243 | 0 | 0 |
| node:module | module | 1 | 137 | 0 | 0 |
| node:stream | module | 1 | 101 | 1 | 101 |
| node:readline | module | 1 | 72 | 0 | 0 |

### zc-core

Nothing waits.

### zc-node-repl-host

| waited on | kind | files waiting | lines waiting directly | files that wait on it ALONE | lines ALONE |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/node-repl-host/src/process-lifecycle.ts | same-crate skeleton | 1 | 395 | 0 | 0 |
| node:path | module | 1 | 395 | 0 | 0 |
| node:fs/promises | module | 1 | 100 | 1 | 100 |

## The first 20 READY files by lines: zc-bootstrap app (of 20 READY)

| file | lines | layer | importers | test cases | not judged modules |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/app/workflow-git-world-read.ts | 427 | 13 | 1 | 3 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-roster-events.ts | 233 | 13 | 3 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-workspace.ts | 233 | 27 | 1 | 12 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-model.ts | 196 | 51 | 1 | 259 | - |
| apps/zcode-cli/packages/bootstrap/src/app/script-workflow-child-source.ts | 194 | 0 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts | 187 | 27 | 4 | 21 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-seat-gate.ts | 186 | 20 | 4 | 22 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-transcript.ts | 182 | 50 | 4 | 81 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts | 167 | 27 | 6 | 262 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-escalation-registry.ts | 162 | 20 | 5 | 186 | - |
| apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts | 127 | 20 | 2 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-queries.ts | 96 | 27 | 2 | 5 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-sink.ts | 88 | 50 | 0 | 8 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-permission.ts | 86 | 20 | 3 | 25 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-tool-target.ts | 74 | 13 | 1 | 17 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-label.ts | 68 | 20 | 1 | 6 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-sequence-capture.ts | 59 | 13 | 1 | 7 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-actor-tools.ts | 58 | 20 | 0 | 346 | - |
| apps/zcode-cli/packages/bootstrap/src/app/workflow-ask-epilogue.ts | 47 | 0 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-lineage.ts | 39 | 13 | 1 | 0 | - |

## The first 13 READY files by lines: zc-bootstrap zcode-protocol (of 13 READY)

| file | lines | layer | importers | test cases | not judged modules |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/transport.ts | 343 | 20 | 1 | 134 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/session-resident-pool.ts | 323 | 0 | 3 | 24 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/usage-stats-builder.ts | 241 | 20 | 1 | 3 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts | 119 | 4 | 6 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/computer-use-operation-event.ts | 88 | 20 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/slash-commands.ts | 69 | 53 | 2 | 13 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/ai-sdk-warning-logger.ts | 53 | 20 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/fork-model-selection.ts | 50 | 20 | 1 | 6 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/protocol-mcp-config.ts | 44 | 20 | 2 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/startup-resource.ts | 40 | 20 | 1 | 6 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/workspace.ts | 35 | 14 | 3 | 3 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/process-child-processes.ts | 27 | 33 | 1 | 1 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol/model-mapper.ts | 17 | 51 | 2 | 0 | - |

## The first 20 READY files by lines: zc-bootstrap zcode-protocol-v4 (of 22 READY)

| file | lines | layer | importers | test cases | not judged modules |
|---|---|---|---|---|---|
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/command-inbox.ts | 509 | 15 | 3 | 119 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts | 451 | 20 | 1 | 8 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts | 385 | 14 | 6 | 133 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-file-change-summaries.ts | 305 | 20 | 1 | 19 | diff |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-projection.ts | 233 | 15 | 1 | 17 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts | 225 | 15 | 3 | 37 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts | 190 | 20 | 1 | 1 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/highspeed-metrics-persistence.ts | 189 | 20 | 1 | 3 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts | 151 | 15 | 2 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-session-resume.ts | 138 | 20 | 1 | 47 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/attachment-refs.ts | 119 | 54 | 5 | 29 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/sessions-index-fanout-throttle.ts | 113 | 0 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts | 102 | 15 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/persistent-command-index.ts | 101 | 15 | 2 | 5 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-workflow-run-deltas.ts | 98 | 15 | 1 | 9 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/assistant-feedback-persistence.ts | 83 | 20 | 1 | 2 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-permission-observation.ts | 54 | 20 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts | 54 | 20 | 1 | 0 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/model-config-mutation.ts | 31 | 54 | 3 | 2 | - |
| apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/task-list-session-membership.ts | 24 | 20 | 2 | 2 | - |

## Circles (ledger column 6, more than one file) that hold a skeleton of this queue

A circle is ported as one step. READY AS ONE STEP: every wait of its skeletons is another skeleton of the same circle, and none is WALL.

### scc 1332: 3 files, 3 skeletons, 725 skeleton lines; waits from outside: 6

- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-types.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-quiescence.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts (zc-bootstrap, skeleton)

### scc 1334: 2 files, 2 skeletons, 975 skeleton lines; waits from outside: 7

- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-holes.ts (zc-bootstrap, skeleton)

### scc 1358: 7 files, 7 skeletons, 2894 skeleton lines; waits from outside: 28

- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-service.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-launch.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-replay.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-introspection.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-submit.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-fill.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-compile.ts (zc-bootstrap, skeleton)

### scc 1433: 13 files, 13 skeletons, 2627 skeleton lines; waits from outside: 11

- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/input-intent.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/executor.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/queue.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/index.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/goal-compact.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-flow.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/fork-edit-retry.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/file-rewind.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/session-mgmt.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/selection-side-session.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/assistant-feedback.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/highspeed-metrics.ts (zc-bootstrap, skeleton)
- apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/commands/handlers/canonical-intent-replay.ts (zc-bootstrap, skeleton)

### scc 1637: 3 files, 1 skeletons, 17 skeleton lines; not READY: it holds a WALL file

- apps/zcode-cli/packages/cli/src/command-center.ts (zc-cli, ported)
- apps/zcode-cli/packages/cli/src/command-center/create.ts (zc-cli, ported)
- apps/zcode-cli/packages/cli/src/tui-login-state.ts (zc-cli, skeleton)

Circles listed: 5; READY AS ONE STEP: 0.

## Check: 10 rows, every 23rd by path, with the import lines that made their waits

- row 1 by path: apps/zcode-cli/packages/adapters/src/index.ts: waits 2, READY no
  - apps/zcode-cli/packages/adapters/src/index.ts:9: * from './provider/index.js' -> apps/zcode-cli/packages/adapters/src/provider/index.ts
  - apps/zcode-cli/packages/adapters/src/index.ts:20: * from './tools/index.js' -> apps/zcode-cli/packages/adapters/src/tools/index.ts
- row 24 by path: apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts: waits 2, READY no
  - apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts:14: isResumableSettlement from './dynamic-workflow-run-observation.js' -> apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-observation.ts
  - apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-progress-payload.ts:15: mintActorSessionId from './workflow-driver.js' -> apps/zcode-cli/packages/bootstrap/src/app/workflow-driver-helpers.ts
- row 47 by path: apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts: waits 2, READY no
  - apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts:8: import from 'node:os' -> node:os
  - apps/zcode-cli/packages/bootstrap/src/app/script-workflow-utils.ts:9: import from 'node:path' -> node:path
- row 70 by path: apps/zcode-cli/packages/bootstrap/src/app/workflow-git-world-read.ts: waits 0, READY yes
- row 93 by path: apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cold-session-resume.ts: waits 0, READY yes
- row 116 by path: apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/conversation-workflow-run-deltas.ts: waits 0, READY yes
- row 139 by path: apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts: waits 3, READY no
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts:49: shouldHideInvalidToolCallFromProduct from '../tool-call-product-visibility.js' -> apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts:50: ProductProjection from './product-projection.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/transcript-hydration.ts:51: HYDRATION_TRACE_ID from './projection-state.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts
- row 162 by path: apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts: waits 7, READY no
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:23: ProtocolRequestError from '../server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:23: parseParams from '../server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:23: requireSession from '../server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:23: ZCodeProtocolAgentServerContext from '../server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:24: getMcpUiAppToolRegistry from './appToolsProtocol.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/appToolsProtocol.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:30: McpUiNotSupportedError from './contract.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/resourceContract.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:30: McpUiResourceRejectedError from './contract.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:30: McpUiServerScopeError from './contract.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:30: McpUiToolAccessError from './contract.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/contract.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:31: clearMcpUiInstanceCalls from './handlers.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:31: createMcpUiHandlers from './handlers.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/handlers.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:32: mcpUiInstances from './instances.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/instances.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/protocol.ts:33: createMcpUiSessionAccess from './sessionAccess.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/mcp-ui/sessionAccess.ts
- row 185 by path: apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts: waits 4, READY no
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:10: import from 'node:fs/promises' -> node:fs/promises
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:39: artifactsOf from '../app/dynamic-workflow-run-observation.js' -> apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-artifact-projection.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:43: resolveDynamicWorkflowJournalStore from '../app/dynamic-workflow-run-service.js' -> apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:43: supportsRunIntrospection from '../app/dynamic-workflow-run-service.js' -> apps/zcode-cli/packages/bootstrap/src/app/dynamic-workflow-run-journal.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:44: parseParams from './server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
  - apps/zcode-cli/packages/bootstrap/src/zcode-protocol/saved-workflows.ts:44: ZCodeProtocolAgentServerContext from './server-types.js' -> apps/zcode-cli/packages/bootstrap/src/zcode-protocol/server-types.ts
- row 208 by path: apps/zcode-cli/packages/cli/src/internal-search/embedded-search-cli.ts: waits 1, READY no
  - apps/zcode-cli/packages/cli/src/internal-search/embedded-search-cli.ts:1: import from 'node:child_process' -> node:child_process
