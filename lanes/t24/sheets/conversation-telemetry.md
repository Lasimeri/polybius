# Port sheet: conversation-telemetry (file layer 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 28 (service-order.tsv gives the node 28 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/zcode_agent/zcode_agent.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/conversation-telemetry/conversationTelemetry.ts (file layer 4)

## packages/services/src/conversation-telemetry/conversationTelemetry.ts

(a) 28 lines; ledger id 2124; Rust file crates/zc-services/src/conversation_telemetry/conversation_telemetry.rs (skeleton)

(b) exports (kind name line):
- interface ConversationTelemetryWorkspaceTarget 5
- interface IConversationTelemetryService 14
- function createConversationTelemetryService 19

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/shared/src/zcode-protocol-v4/telemetry.ts -> crates/zc-shared/src/zcode_protocol_v4/telemetry.rs [ported]: type ConversationTelemetryFact

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
