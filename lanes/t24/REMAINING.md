# What is left of the ledger

Written by lanes/t24/tools/queue_rest.c at commit 6fde1c8 (working tree). Skeleton = Rust file of at most one line. Lines = newline count of the original. Ledger rows with a Rust file: 2115; skeletons: 654.

READY of zc-services is run 5's column in PORT-QUEUE.tsv (416 rows; 0 of them ported since; 0 skeletons of today not in it, counted not READY); its module waits count VALUE imports only. READY of the other crates is PORT-QUEUE-REST.tsv; there type imports count.

| crate | directory | skeleton files | lines | READY files | READY lines |
|---|---|---|---|---|---|
| zc-adapters | (4 directories under 2000 lines) | 7 | 286 | 6 | 266 |
| zc-adapters | SUM | 7 | 286 | 6 | 266 |
| zc-bootstrap | zcode-protocol-v4 | 33 | 18646 | 21 | 3468 |
| zc-bootstrap | app | 66 | 15493 | 20 | 2909 |
| zc-bootstrap | zcode-protocol | 50 | 14062 | 12 | 1330 |
| zc-bootstrap | zcode-protocol-v4/commands | 20 | 4250 | 1 | 119 |
| zc-bootstrap | zcode-protocol/mcp-ui | 13 | 2013 | 1 | 119 |
| zc-bootstrap | (2 directories under 2000 lines) | 15 | 1543 | 4 | 150 |
| zc-bootstrap | SUM | 197 | 56007 | 59 | 8095 |
| zc-cli | (top) | 26 | 2954 | 4 | 341 |
| zc-cli | (2 directories under 2000 lines) | 2 | 497 | 0 | 0 |
| zc-cli | SUM | 28 | 3451 | 4 | 341 |
| zc-core | (4 directories under 2000 lines) | 4 | 832 | 4 | 832 |
| zc-core | SUM | 4 | 832 | 4 | 832 |
| zc-node-repl-host | (1 directory under 2000 lines) | 2 | 495 | 0 | 0 |
| zc-node-repl-host | SUM | 2 | 495 | 0 | 0 |
| zc-services | zcode-agent | 37 | 21997 | 7 | 484 |
| zc-services | bots | 39 | 15315 | 20 | 1603 |
| zc-services | session | 46 | 14450 | 23 | 2908 |
| zc-services | model-provider | 27 | 5136 | 8 | 1223 |
| zc-services | git | 15 | 4778 | 2 | 475 |
| zc-services | (top) | 8 | 3944 | 1 | 16 |
| zc-services | settings-sync | 3 | 2473 | 1 | 30 |
| zc-services | process | 10 | 2254 | 2 | 160 |
| zc-services | cua-permission-broker | 11 | 2027 | 1 | 96 |
| zc-services | subagents | 7 | 2023 | 2 | 448 |
| zc-services | (48 directories under 2000 lines) | 213 | 29807 | 36 | 2053 |
| zc-services | SUM | 416 | 104204 | 103 | 9496 |
| ALL | | 654 | 165275 | 176 | 19030 |

Of these, WALL (crates/zc-cli/src/tui_*): 15 files, 1519 lines, never READY.

## The critical path: the thirty skeletons the most lines wait on, transitively

Over the skeleton-to-skeleton imports of all crates (this tool's resolver, type imports count). The file's own lines are not in its sum. Files of one import circle carry nearly the same sum.

| # | file | crate | own lines | circle | files waiting | lines waiting | READY |
|---|---|---|---|---|---|---|---|
| 1 | packages/services/src/descriptors.ts | zc-services | 16 | - | 150 | 58417 | yes |
| 2 | packages/services/src/plugin-ui-bridge/contract.ts | zc-services | 135 | - | 35 | 34543 | no |
| 3 | packages/services/src/zcode-agent/zcodeAgentPluginParams.ts | zc-services | 241 | - | 29 | 34089 | yes |
| 4 | packages/services/src/plugin-ui-bridge/samplingContract.ts | zc-services | 21 | - | 30 | 33982 | no |
| 5 | packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts | zc-services | 68 | - | 27 | 33900 | no |
| 6 | packages/services/src/project-storage/contract.ts | zc-services | 112 | - | 39 | 33152 | yes |
| 7 | packages/services/src/zcode-agent/zcodeAgent.ts | zc-services | 1031 | - | 26 | 32869 | no |
| 8 | packages/services/src/session/zcodeTaskListTypes.ts | zc-services | 123 | - | 18 | 32017 | yes |
| 9 | apps/zcode-cli/packages/bootstrap/src/tool-call-product-visibility.ts | zc-bootstrap | 22 | - | 68 | 31802 | yes |
| 10 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/cua-app-snapshot.ts | zc-bootstrap | 102 | - | 66 | 31490 | yes |
| 11 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/event-normalizer.ts | zc-bootstrap | 451 | - | 66 | 31490 | yes |
| 12 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/mcp-elicitation.ts | zc-bootstrap | 151 | - | 66 | 31490 | yes |
| 13 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection-bash-progress.ts | zc-bootstrap | 54 | - | 66 | 31490 | yes |
| 14 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-rows.ts | zc-bootstrap | 190 | - | 66 | 31490 | yes |
| 15 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/projection-state.ts | zc-bootstrap | 225 | - | 66 | 31490 | yes |
| 16 | packages/services/src/memoryDiagnostics.ts | zc-services | 26 | - | 7 | 26821 | no |
| 17 | packages/services/src/nodeRequire.ts | zc-services | 16 | - | 17 | 26801 | no |
| 18 | packages/services/src/session/tasksDatabase/controller-remote-schema-v4.ts | zc-services | 17 | - | 18 | 26631 | yes |
| 19 | packages/services/src/session/tasksDatabase/official-glm-selection-v3.ts | zc-services | 35 | - | 18 | 26631 | yes |
| 20 | packages/services/src/session/tasksDatabase/provider-selection-v2.ts | zc-services | 99 | - | 18 | 26631 | yes |
| 21 | packages/services/src/session/tasksDatabase/schema-v1.ts | zc-services | 187 | - | 18 | 26631 | yes |
| 22 | packages/services/src/session/tasksDatabase/source-server-schema-v5.ts | zc-services | 213 | - | 18 | 26631 | yes |
| 23 | packages/services/src/task-groups/migration-v6.ts | zc-services | 10 | - | 18 | 26631 | yes |
| 24 | packages/services/src/session/tasksDatabase/migrations.ts | zc-services | 309 | - | 17 | 26322 | no |
| 25 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/product-projection.ts | zc-bootstrap | 5918 | - | 65 | 25572 | no |
| 26 | packages/services/src/session/tasksDatabase/prepared.ts | zc-services | 18 | - | 13 | 23566 | no |
| 27 | packages/services/src/setting/setting.ts | zc-services | 27 | - | 12 | 23515 | no |
| 28 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/topic-frame-reservation.ts | zc-bootstrap | 13 | - | 60 | 21835 | yes |
| 29 | apps/zcode-cli/packages/bootstrap/src/zcode-protocol-v4/interaction-registry.ts | zc-bootstrap | 385 | - | 63 | 21267 | yes |
| 30 | packages/services/src/session/sessionMailbox.ts | zc-services | 16 | - | 11 | 21105 | yes |

## Self-check: Rust files under crates/ of at most one line that are no ledger row

Rule: the one line is the stub form (starts `//! Port of`, ends `Not yet ported.`) = FORGOTTEN SKELETON; anything else (module declarations, an empty file) = MODULE FILE.

| file | the line | which |
|---|---|---|
| crates/zc-aisdk/src/openai_chat.rs | `//! `openai_chat`: unused slot. ZCodium never calls `createOpenAI(...).chat` (its `openai` kind uses` | module file |
| crates/zc-aisdk/src/openai_chat_prompt.rs | `//! `openai_chat_prompt`: unused slot. ZCodium never calls `createOpenAI(...).chat`; the chat comple` | module file |
| crates/zc-aisdk/src/openai_chat_stream.rs | `//! `openai_chat_stream`: unused slot. ZCodium never calls `createOpenAI(...).chat`; the chat comple` | module file |
| crates/zc-aisdk/tests/openai_chat.rs | `//! Unused slot: ZCodium never calls `createOpenAI(...).chat`; the chat completions differential tes` | module file |

Small Rust files: 658; ledger rows among them: 654; no ledger row: 4 (module files 4, forgotten skeletons 0).
