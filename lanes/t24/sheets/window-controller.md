# Port sheet: window-controller (file layer 2)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 84 (service-order.tsv gives the node 84 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 3 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/session/zcode_task_list_types.rs, crates/zc-services/src/session/zcode_task_service.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/window-controller/windowController.ts (file layer 2)

## packages/services/src/window-controller/windowController.ts

(a) 84 lines; ledger id 2153; Rust file crates/zc-services/src/window_controller/window_controller.rs (skeleton)

(b) exports (kind name line):
- type WindowHostControllerMutation 23
- type WindowHostControllerTaskListItem 34
- interface WindowHostControllerTaskListResult 43
- type WindowHostControllerFrame 47
- interface WindowHostTaskUnreadSignal 52
- interface IWindowControllerService 62
- constant IWindowControllerService 82

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/services/src/session/zcodeTaskListTypes.ts -> crates/zc-services/src/session/zcode_task_list_types.rs [skeleton]: type ZCodeTaskListItem, type ZCodeTaskListQuery, type ZCodeTaskListResult
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type ZCodeArchivedTaskDeletionResult
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/zcode-protocol-v4/controller.ts -> crates/zc-shared/src/zcode_protocol_v4/controller.rs [ported]: type ControllerResyncParams, type ControllerResyncResult, type ControllerSubscribeParams, type ControllerSubscribeResult, type ControllerUnsubscribeParams, type WindowHostControllerTaskFrame, type WindowHostControllerTaskRow, type WindowHostControllerWorkspaceFrame, type WindowHostTaskAddress
- packages/shared/src/zcode-task-types-core.ts -> crates/zc-shared/src/zcode_task_types_core.rs [ported]: type ZCodeTaskMeta

(d) tests that import it (path, lines, cases):
- packages/desktop/test/e2e/conversation-session/manual-review/pending/conversation-session-ssh-remote-new-project-sidebar.test.ts, 430, 1
- packages/desktop/test/windowHostControllerService.test.ts, 849, 13
- packages/desktop/test/windowHostControllerUnreadSignal.test.ts, 341, 11
- packages/ui/src/project-sidebar/activity/hook/contract.test.ts, 125, 1
- packages/ui/src/project-sidebar/activity/refresh/contract.test.ts, 297, 6
- packages/ui/test/groupedTaskViewStreamingStability.test.ts, 526, 3
- packages/ui/test/useGlobalTaskListRemoteConnectionGeneration.test.ts, 125, 1
- packages/ui/test/windowControllerTaskListRegistry.test.ts, 375, 2

(e) what it does to the world (calls):
- none counted
