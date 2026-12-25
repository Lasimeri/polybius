# Port sheet: bot-project-runtime (file layers 0 to 6)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 4, lines: 226 (service-order.tsv gives the node 226 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 4 skeleton files (crates/zc-services/src/model_provider/provider_facade_services.rs, crates/zc-services/src/remote_projects/contract.rs, crates/zc-services/src/session/zcode_task_service.rs, crates/zc-services/src/zcode_agent/zcode_agent.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 10.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/bot-project-runtime/module.ts (file layer 0)
2. packages/services/src/bot-project-runtime/contract.ts (file layer 4)
3. packages/services/src/bot-project-runtime/index.ts (file layer 5)
4. packages/services/src/bot-project-runtime/contract.example.ts (file layer 6)

## packages/services/src/bot-project-runtime/contract.ts

(a) 36 lines; ledger id 2160; Rust file crates/zc-services/src/bot_project_runtime/contract.rs (skeleton)

(b) exports (kind name line):
- type BotRemoteTarget 9
- type BotRuntimeSubscription 10
- interface BotProjectConnection 11
- interface BotProjectRuntimePort 19
- interface BotRemoteRuntimeService 28
- interface IZCodeTaskService 8; passed on from packages/services/src/session/zcodeTaskService.ts
- interface ZCodeAgentAppRuntimePreferences 8; passed on from packages/services/src/zcode-agent/zcodeAgent.ts

(c) leans on:
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: type IModelSelectionService
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type IZCodeTaskService
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService, type ZCodeAgentAppRuntimePreferences

(d) tests that import it (path, lines, cases):
- packages/services/src/bot-project-runtime/contract.test.ts, 158, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/bot-project-runtime/index.ts

(a) 175 lines; ledger id 2161; Rust file crates/zc-services/src/bot_project_runtime/index.rs (skeleton)

(b) exports (kind name line):
- function createBotProjectRuntime 18
- interface BotRemoteRuntimeService 10; passed on from packages/services/src/bot-project-runtime/contract.ts
- interface BotProjectRuntimePort 10; passed on from packages/services/src/bot-project-runtime/contract.ts
- interface BotProjectConnection 10; passed on from packages/services/src/bot-project-runtime/contract.ts

(c) leans on:
- packages/services/src/bot-project-runtime/contract.ts -> crates/zc-services/src/bot_project_runtime/contract.rs [skeleton]: type BotProjectConnection, type BotProjectRuntimePort, type BotRemoteRuntimeService, type BotRemoteTarget, type BotRuntimeSubscription
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type IZCodeTaskService
- packages/shared/src/remote-workspace-identity.ts -> crates/zc-shared/src/remote_workspace_identity.rs [ported]: parseRemoteWorkspaceIdentity, remoteHostIdFromWorkspaceIdentity

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/bots/manual-review/pending/bot-r3-workspace-identity.test.ts, 285, 1
- packages/services/src/bot-project-runtime/contract.test.ts, 158, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/bot-project-runtime/contract.example.ts

(a) 5 lines; ledger id 2159; Rust file crates/zc-services/src/bot_project_runtime/contract_example.rs (skeleton)

(b) exports (kind name line):
- function example 3

(c) leans on:
- packages/services/src/bot-project-runtime/contract.ts -> crates/zc-services/src/bot_project_runtime/contract.rs [skeleton]: type BotProjectRuntimePort, type BotRemoteTarget
- packages/services/src/bot-project-runtime/index.ts -> crates/zc-services/src/bot_project_runtime/index.rs [skeleton]: createBotProjectRuntime

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/bot-project-runtime/module.ts

(a) 10 lines; ledger id 2162; Rust file crates/zc-services/src/bot_project_runtime/module.rs (skeleton)

(b) exports (kind name line):
- constant botProjectRuntimeModule 5

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
