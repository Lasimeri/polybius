# What each area's screens need of the ported base (lane t25, run 2)

Every number below is written by `lanes/t25/areas.awk`. Commands (L = lanes/t25,
ROOT = the original's root, R = the port's repository):

    awk -v out=L/census_lib.h -f L/copy.awk lanes/t24/tools/census.c
    tcc -Wall -Werror -run L/needs.c ROOT R/ledger/port.tsv L/gui.tsv \
        lanes/t24/census.tsv lanes/t24/tools/pkg.jq R L
    awk -F'\t' -v out=L/AREA-NEEDS.md -v gap=L/base-gap.tsv -f L/areas.awk \
        L/gui.tsv L/gui-edges.tsv lanes/t24/banned.tsv

A BASE module is a file of the original outside packages ui, desktop, server,
client and zcode-server-cli. Areas and classes are those of run 1, ASSIGNED BY RULE.
DIRECT = imported by a SCREEN file itself. CLOSURE = reached from the area's SCREEN
files by following GUI files (all classes but TEST, BANNED, ACCOUNT-TIED) up to the
first base file; the value closure follows value imports only. Edges cut at a
target not followed: 145 (BANNED 10, ACCOUNT-TIED 135, TEST 0), over all walks, each edge once.
OUTSIDE = in no ledger row. STAYS-JS = a ledger row of class JS, no Rust file.
`not ported` = SKELETON + LEDGER-MISSING-FILE + OUTSIDE.

## (b) The order of the areas: PORTED share of the CLOSURE, type imports included

| area | screen files | screen lines | closure: base | PORTED | share | SKELETON | OUTSIDE | STAYS-JS | not ported lines | direct: base | PORTED | share | OUTSIDE | not ported lines |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Unknown | 15 | 2613 | 108 | 94 | 0.87 | 10 | 4 | 0 | 2562 | 9 | 9 | 1.00 | 0 | 0 |
| Dialogs | 11 | 5042 | 77 | 66 | 0.86 | 7 | 4 | 0 | 1403 | 9 | 7 | 0.78 | 1 | 209 |
| Tool calls | 42 | 9241 | 98 | 84 | 0.86 | 10 | 4 | 0 | 2562 | 10 | 10 | 1.00 | 0 | 0 |
| Shared | 34 | 10335 | 18 | 15 | 0.83 | 3 | 0 | 0 | 208 | 7 | 5 | 0.71 | 0 | 181 |
| Automations | 8 | 5532 | 119 | 93 | 0.78 | 21 | 5 | 0 | 4840 | 7 | 7 | 1.00 | 0 | 0 |
| Side panes | 45 | 14136 | 174 | 133 | 0.76 | 32 | 9 | 0 | 6366 | 10 | 7 | 0.70 | 1 | 1195 |
| Workflows | 99 | 21462 | 172 | 131 | 0.76 | 32 | 9 | 0 | 6366 | 22 | 19 | 0.86 | 0 | 1103 |
| Plugin store | 5 | 2289 | 109 | 83 | 0.76 | 21 | 5 | 0 | 4747 | 5 | 5 | 1.00 | 0 | 0 |
| Composer | 24 | 11707 | 128 | 97 | 0.76 | 23 | 8 | 0 | 5281 | 19 | 18 | 0.95 | 0 | 73 |
| Chat | 48 | 24117 | 181 | 137 | 0.76 | 35 | 9 | 0 | 6487 | 35 | 33 | 0.94 | 1 | 621 |
| Settings | 85 | 28613 | 175 | 131 | 0.75 | 37 | 7 | 0 | 6009 | 43 | 36 | 0.84 | 1 | 524 |
| Boot | 21 | 5365 | 217 | 162 | 0.75 | 45 | 10 | 0 | 7500 | 14 | 11 | 0.79 | 0 | 267 |
| Remote | 34 | 10101 | 116 | 86 | 0.74 | 25 | 5 | 0 | 4896 | 27 | 18 | 0.67 | 0 | 1599 |
| Shell | 5 | 4645 | 189 | 139 | 0.74 | 40 | 10 | 0 | 7040 | 5 | 5 | 1.00 | 0 | 0 |
| Header | 15 | 4559 | 68 | 50 | 0.74 | 15 | 3 | 0 | 3339 | 6 | 6 | 1.00 | 0 | 0 |
| Sidebar | 63 | 18692 | 128 | 92 | 0.72 | 28 | 8 | 0 | 5714 | 17 | 12 | 0.71 | 0 | 418 |
| Resources | 7 | 1272 | 7 | 5 | 0.71 | 2 | 0 | 0 | 81 | 4 | 4 | 1.00 | 0 | 0 |
| Bots | 8 | 2543 | 9 | 6 | 0.67 | 3 | 0 | 0 | 208 | 2 | 2 | 1.00 | 0 | 0 |

Value imports only (the same order):

| area | closure: base | PORTED | share | OUTSIDE | not ported lines | direct: base | PORTED | share | OUTSIDE | not ported lines | GUI files walked (screens included) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Unknown | 70 | 67 | 0.96 | 3 | 764 | 7 | 7 | 1.00 | 0 | 0 | 405 |
| Dialogs | 46 | 43 | 0.93 | 3 | 555 | 5 | 4 | 0.80 | 1 | 82 | 248 |
| Tool calls | 61 | 58 | 0.95 | 3 | 764 | 6 | 6 | 1.00 | 0 | 0 | 360 |
| Shared | 9 | 9 | 1.00 | 0 | 0 | 2 | 2 | 1.00 | 0 | 0 | 99 |
| Automations | 62 | 55 | 0.89 | 3 | 1996 | 6 | 6 | 1.00 | 0 | 0 | 341 |
| Side panes | 104 | 95 | 0.91 | 5 | 2245 | 1 | 1 | 1.00 | 0 | 0 | 943 |
| Workflows | 104 | 95 | 0.91 | 5 | 2245 | 9 | 8 | 0.89 | 0 | 4 | 847 |
| Plugin store | 17 | 15 | 0.88 | 2 | 473 | 3 | 3 | 1.00 | 0 | 0 | 329 |
| Composer | 50 | 44 | 0.88 | 4 | 1895 | 8 | 8 | 1.00 | 0 | 0 | 447 |
| Chat | 108 | 99 | 0.92 | 5 | 2245 | 12 | 12 | 1.00 | 0 | 0 | 840 |
| Settings | 87 | 77 | 0.89 | 4 | 2078 | 19 | 17 | 0.89 | 1 | 27 | 599 |
| Boot | 134 | 121 | 0.90 | 6 | 2848 | 7 | 7 | 1.00 | 0 | 0 | 1463 |
| Remote | 39 | 35 | 0.90 | 2 | 1616 | 12 | 12 | 1.00 | 0 | 0 | 369 |
| Shell | 115 | 104 | 0.90 | 6 | 2412 | 3 | 3 | 1.00 | 0 | 0 | 1217 |
| Header | 27 | 25 | 0.93 | 2 | 473 | 2 | 2 | 1.00 | 0 | 0 | 201 |
| Sidebar | 48 | 42 | 0.88 | 4 | 1970 | 9 | 9 | 1.00 | 0 | 0 | 515 |
| Resources | 4 | 4 | 1.00 | 0 | 0 | 2 | 2 | 1.00 | 0 | 0 | 26 |
| Bots | 4 | 4 | 1.00 | 0 | 0 | 2 | 2 | 1.00 | 0 | 0 | 53 |

## (c) The gap: needed base files that stand in NO ledger row

All of them are in `lanes/t25/base-gap.tsv`: 10 files, 1859 lines. Needed by a value import somewhere in the closure: 6 files, 1125 lines. Imported directly by a screen: 4 files, 843 lines. Banned by path (lanes/t24/banned.tsv): 0.

The 30 that the most screen files need by closure:

| module | lines | screen files, closure | screen files, direct | areas | use |
|---|---|---|---|---|---|
| packages/rpc/src/foundation.ts | 260 | 152 | 1 | 15 | value |
| packages/rpc/src/channels.shared.ts | 67 | 144 | 0 | 15 | type-only |
| packages/rpc/src/proxy-channel.ts | 213 | 144 | 0 | 15 | value |
| packages/rpc/src/serialization.ts | 291 | 86 | 0 | 13 | value |
| packages/services/src/coding-plan-subscription/codingPlanSubscription.ts | 130 | 55 | 0 | 11 | type-only |
| packages/shared/src/workspaceFileSearch.ts | 272 | 25 | 0 | 7 | value |
| packages/services/src/usage-stats/usageStats.ts | 43 | 24 | 0 | 8 | type-only |
| packages/zcode-cua/broker-ports.js | 7 | 17 | 1 | 7 | value |
| packages/services/src/conversation-share/conversationShare.ts | 494 | 12 | 1 | 5 | type-only |
| packages/shared/src/workspaceFileEntriesCodec.ts | 82 | 7 | 1 | 4 | value |

No needed file is banned by path.


Banned by path is the vendor-name rule only. Needed files whose path holds one of run 1's
account words (the owner banned all account code of the vendor; for the coordinator to decide):

- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts, 130 lines, 55 screen files by closure, type-only
- packages/services/src/conversation-share/conversationShare.ts, 494 lines, 12 screen files by closure, type-only

## (a) Per area

### Unknown

SCREEN files 15, lines 2613. Base modules: direct 9 (PORTED 9), closure 108 (PORTED 94).

Largest SCREEN files (lines):

- packages/ui/src/ToolCallBlocks.tsx 400
- packages/ui/src/AssistantPreviewCards.tsx 350
- packages/ui/src/WorkspacePluginPreview.tsx 248
- packages/ui/src/TaskActionMenuContent.tsx 217
- packages/ui/src/TaskInteractionBadge.tsx 210
- packages/ui/src/ControlHintTooltip.tsx 205
- packages/ui/src/AssistantCodeCommentCards.tsx 184
- packages/ui/src/TodoPanel.tsx 178
- packages/ui/src/WorkspaceHelpMenuButton.tsx 175
- packages/ui/src/TaskRenameDialog.tsx 114
- packages/ui/src/openWorkspacePageThemeHero.tsx 102
- packages/ui/src/BackgroundTaskElapsedLabel.tsx 79
- packages/ui/src/UpdateReleaseNotesTooltip.tsx 64
- packages/ui/src/InteractionRequestOriginBadge.tsx 46
- packages/ui/src/NewTaskButtonGroup.tsx 41

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (14): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 11 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 10 (type)
- packages/services/src/accessor.ts 127 SKELETON 6 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 3 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 3
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 3
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 3 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 1
- packages/services/src/plugin-ui-bridge/appToolsContract.ts 47 SKELETON 1 (type)
- packages/services/src/plugin-ui-bridge/contract.ts 135 SKELETON 1 (type)
- packages/services/src/plugin-ui-bridge/samplingContract.ts 21 SKELETON 1 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 1 (type)
- packages/services/src/subagents/subagents.ts 45 SKELETON 1 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 1 (type)

### Dialogs

SCREEN files 11, lines 5042. Base modules: direct 9 (PORTED 7), closure 77 (PORTED 66).

Largest SCREEN files (lines):

- packages/ui/src/ElicitationDialog.tsx 1165
- packages/ui/src/command-center/CommandCenterDialog.tsx 1072
- packages/ui/src/PermissionDialog.tsx 1036
- packages/ui/src/TaskSearchDialog.tsx 417
- packages/ui/src/DirectoryBrowser.tsx 404
- packages/ui/src/quickpick/TaskFindDialog.tsx 389
- packages/ui/src/ConfirmDialog.tsx 209
- packages/ui/src/quickpick/QuickPickCommandDialog.tsx 111
- packages/ui/src/quickpick/HighlightedMatchText.tsx 98
- packages/ui/src/resource-manager/storage/StorageCleanConfirmDialog.tsx 88
- packages/ui/src/AlertDialogHost.tsx 53

DIRECT, needed and not PORTED (2): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/shared/src/workspaceFileEntriesCodec.ts 82 OUTSIDE-LEDGER 1

CLOSURE, needed and not PORTED (11): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 10 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 10 (type)
- packages/services/src/accessor.ts 127 SKELETON 4 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 3 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 3
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 3
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 3 (type)
- packages/services/src/window-controller/windowController.ts 84 SKELETON 2 (type)
- packages/services/src/file/file.ts 82 SKELETON 1 (type)
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 1 (type)
- packages/shared/src/workspaceFileEntriesCodec.ts 82 OUTSIDE-LEDGER 1

### Tool calls

SCREEN files 42, lines 9241. Base modules: direct 10 (PORTED 10), closure 98 (PORTED 84).

Largest SCREEN files (lines):

- packages/ui/src/ToolCallBlocks/renderers/cua.tsx 504
- packages/ui/src/ToolCallBlocks/renderers/explore.tsx 490
- packages/ui/src/ToolCallBlocks/renderers/edit.tsx 480
- packages/ui/src/ToolCallBlocks/renderers/list-models.tsx 429
- packages/ui/src/ToolCallBlocks/renderers/agent.tsx 413
- packages/ui/src/ToolCallBlocks/renderers/node-repl.tsx 405
- packages/ui/src/ToolCallBlocks/renderers/execute.tsx 392
- packages/ui/src/ToolCallBlocks/renderers/mcp.tsx 364
- packages/ui/src/ToolCallBlocks/ToolLayout.tsx 363
- packages/ui/src/ToolCallBlocks/renderers/changes-group.tsx 319
- packages/ui/src/ToolCallBlocks/renderers/read.tsx 316
- packages/ui/src/ToolCallBlocks/renderers/read-session-context.tsx 287
- packages/ui/src/ToolCallBlocks/renderers/cua-group.tsx 282
- packages/ui/src/ToolCallBlocks/QueuedSummaryContent.tsx 254
- packages/ui/src/ToolCallBlocks/ToolSummaryRow.tsx 235
- the other 27 files together 3708

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (14): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 38 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 38 (type)
- packages/services/src/accessor.ts 127 SKELETON 33 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 6
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 5 (type)
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 5
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 5
- packages/services/src/plugin-ui-bridge/appToolsContract.ts 47 SKELETON 5 (type)
- packages/services/src/plugin-ui-bridge/contract.ts 135 SKELETON 5 (type)
- packages/services/src/plugin-ui-bridge/samplingContract.ts 21 SKELETON 5 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 5 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 5 (type)
- packages/services/src/subagents/subagents.ts 45 SKELETON 5 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 5 (type)

### Shared

SCREEN files 34, lines 10335. Base modules: direct 7 (PORTED 5), closure 18 (PORTED 15).

Largest SCREEN files (lines):

- packages/ui/src/components/ai-elements/markdown-table.tsx 1420
- packages/ui/src/components/ai-elements/prompt-input.tsx 753
- packages/ui/src/components/ai-elements/diagram-preview-dialog.tsx 702
- packages/ui/src/components/ai-elements/reasoning.tsx 577
- packages/ui/src/components/ai-elements/code-block.tsx 550
- packages/ui/src/components/ai-elements/stack-trace.tsx 483
- packages/ui/src/components/ui/toast.tsx 466
- packages/ui/src/components/ai-elements/schema-display.tsx 418
- packages/ui/src/components/ai-elements/context.tsx 397
- packages/ui/src/components/ai-elements/markdown-image.tsx 391
- packages/ui/src/components/ai-elements/test-results.tsx 389
- packages/ui/src/components/ai-elements/commit.tsx 354
- packages/ui/src/components/ai-elements/mermaid-block.tsx 328
- packages/ui/src/components/ai-elements/environment-variables.tsx 302
- packages/ui/src/components/ai-elements/jsx-preview.tsx 294
- the other 19 files together 2511

DIRECT, needed and not PORTED (2): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/services/src/broadcast/broadcast.ts 54 SKELETON 1 (type)

CLOSURE, needed and not PORTED (3): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 16 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 15 (type)
- packages/services/src/accessor.ts 127 SKELETON 2 (type)

### Automations

SCREEN files 8, lines 5532. Base modules: direct 7 (PORTED 7), closure 119 (PORTED 93).

Largest SCREEN files (lines):

- packages/ui/src/settings/AutomationEditView.tsx 2912
- packages/ui/src/settings/AutomationsSection.tsx 1964
- packages/ui/src/ToolCallBlocks/renderers/cron-create.tsx 223
- packages/ui/src/settings/AutomationDesignPrimitives.tsx 148
- packages/ui/src/settings/AutomationInstructionsComposer.tsx 122
- packages/ui/src/settings/AutomationScheduleBadge.tsx 73
- packages/ui/src/settings/AutomationSwitchToggle.tsx 50
- packages/ui/src/settings/AutomationsMainBreadcrumbFrame.tsx 40

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (26): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 4 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 4 (type)
- packages/services/src/accessor.ts 127 SKELETON 3 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 2 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 2
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 2
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 2 (type)
- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 2
- packages/services/src/project-storage/contract.ts 112 SKELETON 2
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 2 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 2
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 1
- packages/services/src/client-scenes/clientScenes.ts 65 SKELETON 1 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 1 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 1 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 1 (type)
- packages/services/src/index.ts 416 SKELETON 1 (type)
- packages/services/src/project/contract.ts 60 SKELETON 1 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 1 (type)
- packages/services/src/session/automationCronValidation.ts 85 SKELETON 1
- and 6 more

### Side panes

SCREEN files 45, lines 14136. Base modules: direct 10 (PORTED 7), closure 174 (PORTED 133).

Largest SCREEN files (lines):

- packages/ui/src/PreviewPane.tsx 1806
- packages/ui/src/app-shell/AnimatedSidePanePanel.tsx 1537
- packages/ui/src/terminal/TerminalSession.tsx 1124
- packages/ui/src/components/ui/code-viewer.tsx 790
- packages/ui/src/TreemappingPane.tsx 696
- packages/ui/src/side-pane-full-view/ConversationHost.tsx 609
- packages/ui/src/app-shell/SidePaneTabTrigger.tsx 568
- packages/ui/src/GitPane.tsx 546
- packages/ui/src/previewPaneContent.tsx 458
- packages/ui/src/ModelTrajectoryPaneParts.tsx 422
- packages/ui/src/Terminal.tsx 387
- packages/ui/src/ModelTrajectoryPane.tsx 345
- packages/ui/src/git-graph/GitGraphPane.tsx 336
- packages/ui/src/ModelTrajectoryExpandableMessage.tsx 335
- packages/ui/src/DeveloperToolsPane.tsx 326
- the other 30 files together 3851

DIRECT, needed and not PORTED (3): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 5 (type)
- packages/services/src/accessor.ts 127 SKELETON 4 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 1 (type)

CLOSURE, needed and not PORTED (41): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 35 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 34 (type)
- packages/services/src/accessor.ts 127 SKELETON 20 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 10
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 10 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 9 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 7 (type)
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 7
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 6
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 5
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 3 (type)
- packages/services/src/client-scenes/clientScenes.ts 65 SKELETON 2 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 2 (type)
- packages/services/src/conversation-share/conversationShare.ts 494 OUTSIDE-LEDGER 2 (type)
- packages/services/src/cua-permission-broker/cuaPermissionService.ts 55 SKELETON 2 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 2 (type)
- packages/services/src/gen-ui/contract.ts 27 SKELETON 2 (type)
- packages/services/src/git/git.ts 55 SKELETON 2 (type)
- packages/services/src/index.ts 416 SKELETON 2 (type)
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 2 (type)
- and 21 more

### Workflows

SCREEN files 99, lines 21462. Base modules: direct 22 (PORTED 19), closure 172 (PORTED 131).

Largest SCREEN files (lines):

- packages/ui/src/app-shell/WorkflowRunSidePane.tsx 488
- packages/ui/src/components/workflow-timeline/WorkflowTimeline.tsx 480
- packages/ui/src/app-shell/WorkflowRunSidePaneSections.tsx 463
- packages/ui/src/ToolCallBlocks/renderers/create-workflow.tsx 462
- packages/ui/src/app-shell/WorkflowArtifactSidePane.tsx 444
- packages/ui/src/settings/saved-workflows/SavedWorkflowProjectGroup.tsx 438
- packages/ui/src/settings/saved-workflows/SavedWorkflowDetailView.tsx 428
- packages/ui/src/settings/saved-workflows/SavedWorkflowsSection.tsx 422
- packages/ui/src/app-shell/WorkflowRunPhaseList.tsx 411
- packages/ui/src/components/workflow-timeline/WorkflowRunDigest.tsx 388
- packages/ui/src/app-shell/WorkflowWorkspaceCard.tsx 386
- packages/ui/src/app-shell/workflow-artifacts/presets/ArtifactChartView.tsx 380
- packages/ui/src/components/workflow-timeline/WorkflowRunSaveControls.tsx 370
- packages/ui/src/app-shell/WorkflowWorkspaceSidePane.tsx 368
- packages/ui/src/app-shell/WorkflowRunSpineParts.tsx 356
- the other 84 files together 15178

DIRECT, needed and not PORTED (3): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 1
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 1 (type)
- packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts 68 SKELETON 1 (type)

CLOSURE, needed and not PORTED (41): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 85 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 85 (type)
- packages/services/src/accessor.ts 127 SKELETON 36 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 23 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 23
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 23
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 23 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 23
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 21
- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 10
- packages/services/src/zcode-agent/zcodeAgentWorkflowParams.ts 68 SKELETON 9 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 8 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 7 (type)
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 7 (type)
- packages/services/src/zcode-agent/zcodeAgentPluginParams.ts 241 SKELETON 7 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 6 (type)
- packages/services/src/index.ts 416 SKELETON 6 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 6
- packages/services/src/project/contract.ts 60 SKELETON 6 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 6 (type)
- and 21 more

### Plugin store

SCREEN files 5, lines 2289. Base modules: direct 5 (PORTED 5), closure 109 (PORTED 83).

Largest SCREEN files (lines):

- packages/ui/src/settings/PluginStorePage.tsx 659
- packages/ui/src/settings/PluginStoreListView.tsx 569
- packages/ui/src/settings/PluginStoreDetailView.tsx 492
- packages/ui/src/settings/PluginStoreCard.tsx 399
- packages/ui/src/settings/PluginStoreSourcesDialog.tsx 170

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (26): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 5 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 5 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 2 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 1 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 1
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 1
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 1 (type)
- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 1 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 1 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 1 (type)
- packages/services/src/index.ts 416 SKELETON 1 (type)
- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 1 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 1 (type)
- packages/services/src/project/contract.ts 60 SKELETON 1 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 1 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 1 (type)
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 1 (type)
- packages/services/src/skills/skills.ts 48 SKELETON 1 (type)
- packages/services/src/source-server-management/sourceServerManagement.ts 75 SKELETON 1 (type)
- and 6 more

### Composer

SCREEN files 24, lines 11707. Base modules: direct 19 (PORTED 18), closure 128 (PORTED 97).

Largest SCREEN files (lines):

- packages/ui/src/v4/ConversationComposer.tsx 2272
- packages/ui/src/LexicalChatInput.tsx 1526
- packages/ui/src/v4/composer/V4ComposerToolbar.tsx 1175
- packages/ui/src/chat-input-toolbar/contextUsage.tsx 1024
- packages/ui/src/mentions/MentionPlugin.tsx 747
- packages/ui/src/ModelConfigSelect.tsx 667
- packages/ui/src/project-sidebar/ProjectComposerMenu.tsx 588
- packages/ui/src/chat-input-toolbar/display.tsx 498
- packages/ui/src/prompt-editor/ChatPromptEditor.tsx 495
- packages/ui/src/SlashCommandPlugin.tsx 461
- packages/ui/src/mentions/components/MentionPanel.tsx 446
- packages/ui/src/chat-input-toolbar/ThoughtLevelCycleControl.tsx 391
- packages/ui/src/prompt-editor/ChatPromptActionMenu.tsx 340
- packages/ui/src/v4/composer/V4ComposerModeControls.tsx 223
- packages/ui/src/v4/composer/ConversationBackgroundWorkTrigger.tsx 148
- the other 9 files together 706

DIRECT, needed and not PORTED (1): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/remote-projects/contract.ts 73 SKELETON 1 (type)

CLOSURE, needed and not PORTED (31): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 19 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 19 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 10
- packages/services/src/accessor.ts 127 SKELETON 10 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 9 (type)
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 9
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 9 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 6
- packages/services/src/subagents/subagents.ts 45 SKELETON 5 (type)
- packages/shared/src/workspaceFileSearch.ts 272 OUTSIDE-LEDGER 5
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 3 (type)
- packages/services/src/usage-stats/usageStats.ts 43 OUTSIDE-LEDGER 3 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 2 (type)
- packages/services/src/cua-permission-broker/cuaPermissionService.ts 55 SKELETON 2 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 2 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 2
- packages/zcode-cua/broker-ports.js 7 OUTSIDE-LEDGER 2
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 1 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 1 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 1 (type)
- and 11 more

### Chat

SCREEN files 48, lines 24117. Base modules: direct 35 (PORTED 33), closure 181 (PORTED 137).

Largest SCREEN files (lines):

- packages/ui/src/v4/SessionPane.tsx 4858
- packages/ui/src/v4/ConversationRowView.tsx 2323
- packages/ui/src/v4/ConversationStatusPanel.tsx 2228
- packages/ui/src/v4/ConversationTimeline.tsx 2208
- packages/ui/src/v4/ConversationTurnGroup.tsx 1757
- packages/ui/src/components/ai-elements/message.tsx 1670
- packages/ui/src/v4/ConversationDraftSuggestedPromptsContainer.tsx 732
- packages/ui/src/v4/WorkbenchPane.tsx 643
- packages/ui/src/v4/V4WorkspaceChatArea.tsx 612
- packages/ui/src/v4/V4InteractionDialogs.tsx 441
- packages/ui/src/ChatEmptyState.tsx 430
- packages/ui/src/v4/ConversationFileSummaryPanel.tsx 412
- packages/ui/src/v4/ConversationQueuePanel.tsx 410
- packages/ui/src/ChatErrorBanner.tsx 377
- packages/ui/src/v4/V4ConversationContext.tsx 359
- the other 33 files together 4657

DIRECT, needed and not PORTED (2): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/services/src/conversation-share/conversationShare.ts 494 OUTSIDE-LEDGER 1 (type)

CLOSURE, needed and not PORTED (44): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 40 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 40 (type)
- packages/services/src/accessor.ts 127 SKELETON 21 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 15 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 15
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 15
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 15 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 15
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 14
- packages/services/src/plugin-ui-bridge/appToolsContract.ts 47 SKELETON 11 (type)
- packages/services/src/plugin-ui-bridge/contract.ts 135 SKELETON 11 (type)
- packages/services/src/plugin-ui-bridge/samplingContract.ts 21 SKELETON 11 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 11 (type)
- packages/services/src/subagents/subagents.ts 45 SKELETON 11 (type)
- packages/services/src/gen-ui/contract.ts 27 SKELETON 10 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 10
- packages/shared/src/workspaceFileSearch.ts 272 OUTSIDE-LEDGER 10
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 7 (type)
- packages/services/src/client-scenes/clientScenes.ts 65 SKELETON 6 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 6 (type)
- and 24 more

### Settings

SCREEN files 85, lines 28613. Base modules: direct 43 (PORTED 36), closure 175 (PORTED 131).

Largest SCREEN files (lines):

- packages/ui/src/settings/SubagentsSection.tsx 1849
- packages/ui/src/SettingsPage.tsx 1634
- packages/ui/src/settings/McpSettingsSection.tsx 1605
- packages/ui/src/settings/ExternalAgentImportDialog.tsx 1446
- packages/ui/src/settings/PluginsSection.tsx 1405
- packages/ui/src/settings/model-provider-section/Detail.tsx 1264
- packages/ui/src/settings/ModelProviderSection.tsx 1165
- packages/ui/src/settings/model-provider-section/StatusCards.tsx 1022
- packages/ui/src/settings/SkillsSection.tsx 1007
- packages/ui/src/settingsPageHelpers.tsx 935
- packages/ui/src/settings/model-provider-section/InlineEditableProviderCard.tsx 890
- packages/ui/src/settings/ComputerUseSection.tsx 819
- packages/ui/src/settings/model-provider-section/ProviderCardSections.tsx 692
- packages/ui/src/settings/HooksSection.tsx 575
- packages/ui/src/settings/CommandsSection.tsx 506
- the other 70 files together 11799

DIRECT, needed and not PORTED (7): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/memory/memory.ts 65 SKELETON 2 (type)
- packages/services/src/cua-permission-broker/cuaPermissionService.ts 55 SKELETON 1 (type)
- packages/services/src/mcp-sync/mcpSync.ts 47 SKELETON 1 (type)
- packages/services/src/orcarouter/service.ts 289 SKELETON 1 (type)
- packages/services/src/settings-sync/settingsSync.ts 41 SKELETON 1 (type)
- packages/services/src/zcode-agent/zcodeAgentErrors.ts 20 SKELETON 1
- packages/zcode-cua/broker-ports.js 7 OUTSIDE-LEDGER 1

CLOSURE, needed and not PORTED (44): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 78 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 77 (type)
- packages/services/src/accessor.ts 127 SKELETON 32 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 15 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 15
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 15
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 15 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 14
- packages/services/src/remote-projects/contract.ts 73 SKELETON 14 (type)
- packages/services/src/project-catalog/contract.ts 14 SKELETON 12 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 9 (type)
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 6 (type)
- packages/services/src/settings-sync/settingsSync.ts 41 SKELETON 6 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 6
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 5 (type)
- packages/services/src/zcode-session/zcodeSession.ts 172 SKELETON 5 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 4
- packages/services/src/feedback/feedback.ts 67 SKELETON 4 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 4 (type)
- packages/services/src/index.ts 416 SKELETON 4 (type)
- and 24 more

### Boot

SCREEN files 21, lines 5365. Base modules: direct 14 (PORTED 11), closure 217 (PORTED 162).

Largest SCREEN files (lines):

- packages/ui/src/Root.tsx 1326
- packages/ui/src/WelcomeScreen.tsx 564
- packages/ui/src/onboarding/OnboardingDialog.tsx 518
- packages/ui/src/onboarding/OccupationOnboarding.tsx 400
- packages/ui/src/onboarding/OnboardingFlowParts.tsx 390
- packages/ui/src/onboarding/OnboardingDialogParts.tsx 300
- packages/ui/src/login/LoginApiKeyForm.tsx 294
- packages/ui/src/data-root-decision/DataRootDecisionApp.tsx 281
- packages/ui/src/root/RootWorkspaceContent.tsx 215
- packages/ui/src/settings-sync/SettingsSyncSelectionStep.tsx 194
- packages/ui/src/root/GlobalDatabaseStartupLoading.tsx 151
- packages/ui/src/onboarding/OnboardingAgentsFileStep.tsx 98
- packages/ui/src/root/DiffsWorkerPoolProvider.tsx 95
- packages/ui/src/root/PostUpdateReleaseNotesDialog.tsx 85
- packages/ui/src/onboarding/OccupationOnboardingVisual.tsx 79
- the other 6 files together 375

DIRECT, needed and not PORTED (3): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 1 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 1 (type)

CLOSURE, needed and not PORTED (55): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 17 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 16 (type)
- packages/services/src/accessor.ts 127 SKELETON 10 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 5 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 5
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 5
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 5 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 5 (type)
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 5 (type)
- packages/services/src/settings-sync/settingsSync.ts 41 SKELETON 5 (type)
- packages/services/src/zcode-session/zcodeSession.ts 172 SKELETON 5 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 3
- packages/services/src/client-scenes/clientScenes.ts 65 SKELETON 3 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 3 (type)
- packages/services/src/commands/commands.ts 28 SKELETON 3 (type)
- packages/services/src/cua-permission-broker/cuaPermissionService.ts 55 SKELETON 3 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 3 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 3 (type)
- packages/services/src/hooks/hooks.ts 45 SKELETON 3 (type)
- packages/services/src/index.ts 416 SKELETON 3
- and 35 more

### Remote

SCREEN files 34, lines 10101. Base modules: direct 27 (PORTED 18), closure 116 (PORTED 86).

Largest SCREEN files (lines):

- packages/ui/src/settings/RemotePluginSyncDialog.tsx 1903
- packages/ui/src/RemoteConnectionFields.tsx 900
- packages/ui/src/SSHDialog.tsx 730
- packages/ui/src/settings/RemoteMcpSyncDialog.tsx 587
- packages/ui/src/source-server-settings/SourceServerManagementPanel.tsx 553
- packages/ui/src/RemoteConnectionDialogContent.tsx 539
- packages/ui/src/source-server-settings/SourceServerDeviceCard.tsx 528
- packages/ui/src/settings/RemoteSkillSyncDialog.tsx 495
- packages/ui/src/settings/RemoteSyncActions.tsx 344
- packages/ui/src/project-sidebar/ChatRemoteFolderSelection.tsx 321
- packages/ui/src/project-sidebar/RemoteConnectionProgressSection.tsx 232
- packages/ui/src/project-sidebar/RemoteProjectList.tsx 216
- packages/ui/src/source-server-settings/EditConnectionProfileDialog.tsx 209
- packages/ui/src/remote-connection/RemoteConnectionConnectingStep.tsx 200
- packages/ui/src/WorkspaceSidebar/RemoteProjectDetailsPopover.tsx 193
- the other 19 files together 2151

DIRECT, needed and not PORTED (9): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/remote-projects/contract.ts 73 SKELETON 5 (type)
- packages/services/src/mcp-sync/mcpSync.ts 47 SKELETON 3 (type)
- packages/services/src/plugin-sync/pluginSync.ts 44 SKELETON 3 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 3 (type)
- packages/services/src/skill-sync/skillSync.ts 30 SKELETON 3 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 3 (type)
- packages/services/src/project/contract.ts 60 SKELETON 2 (type)
- packages/services/src/accessor.ts 127 SKELETON 1 (type)
- packages/services/src/source-server-management/sourceServerManagement.ts 75 SKELETON 1 (type)

CLOSURE, needed and not PORTED (30): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 33 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 33 (type)
- packages/services/src/accessor.ts 127 SKELETON 14 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 13
- packages/services/src/source-server-management/sourceServerManagement.ts 75 SKELETON 12 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 11 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 11
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 11
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 11 (type)
- packages/services/src/index.ts 416 SKELETON 10 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 9 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 7 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 7 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 7 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 7 (type)
- packages/services/src/mcp-sync/mcpSync.ts 47 SKELETON 7 (type)
- packages/services/src/plugin-sync/pluginSync.ts 44 SKELETON 7 (type)
- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 7 (type)
- packages/services/src/project-storage/contract.ts 112 SKELETON 7
- packages/services/src/project/contract.ts 60 SKELETON 7 (type)
- and 10 more

### Shell

SCREEN files 5, lines 4645. Base modules: direct 5 (PORTED 5), closure 189 (PORTED 139).

Largest SCREEN files (lines):

- packages/ui/src/app-shell/WorkspaceShellLayout.tsx 2761
- packages/ui/src/App.tsx 1337
- packages/ui/src/ErrorBoundary.tsx 454
- packages/ui/src/app-shell/SelectionSideChatPane.tsx 52
- packages/ui/src/global-notice/GlobalNoticeSurface.tsx 41

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (50): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 3 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 3
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 3
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 3
- packages/services/src/accessor.ts 127 SKELETON 3 (type)
- packages/services/src/broadcast/broadcast.ts 54 SKELETON 3 (type)
- packages/services/src/client-scenes/clientScenes.ts 65 SKELETON 3 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 3 (type)
- packages/services/src/conversation-share/conversationShare.ts 494 OUTSIDE-LEDGER 3 (type)
- packages/services/src/cua-permission-broker/cuaPermissionService.ts 55 SKELETON 3 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 3 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 3 (type)
- packages/services/src/gen-ui/contract.ts 27 SKELETON 3 (type)
- packages/services/src/git/git.ts 55 SKELETON 3 (type)
- packages/services/src/index.ts 416 SKELETON 3 (type)
- packages/services/src/model-provider/providerFacadeServices.ts 284 SKELETON 3 (type)
- packages/services/src/plugin-ui-bridge/appToolsContract.ts 47 SKELETON 3 (type)
- packages/services/src/plugin-ui-bridge/contract.ts 135 SKELETON 3 (type)
- packages/services/src/plugin-ui-bridge/samplingContract.ts 21 SKELETON 3 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 3 (type)
- and 30 more

### Header

SCREEN files 15, lines 4559. Base modules: direct 6 (PORTED 6), closure 68 (PORTED 50).

Largest SCREEN files (lines):

- packages/ui/src/GitActionMenu.tsx 1398
- packages/ui/src/WorkspaceHeaderSections.tsx 809
- packages/ui/src/git-branch-switcher/GitBranchDialogs.tsx 398
- packages/ui/src/GitBranchSwitcher.tsx 384
- packages/ui/src/file-menu/ArtifactOpenAsFileButton.tsx 334
- packages/ui/src/OpenSplitButton.tsx 304
- packages/ui/src/WorkspaceHeader.tsx 252
- packages/ui/src/WorkspaceEditorButtonGroup.tsx 198
- packages/ui/src/file-menu/FileApplicationSubmenu.tsx 126
- packages/ui/src/file-menu/FileApplicationChoices.tsx 87
- packages/ui/src/file-menu/FileSaveAsMenuItem.tsx 79
- packages/ui/src/WorkspaceHeaderSections/WorkspaceHeaderActionSection.tsx 73
- packages/ui/src/WorkspaceHeaderSections/WorkspaceContextPath.tsx 40
- packages/ui/src/WorkspaceHeaderSections/WorkspaceLastActivity.tsx 39
- packages/ui/src/file-menu/DefaultFileApplicationLabel.tsx 38

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (18): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 14 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 14 (type)
- packages/services/src/accessor.ts 127 SKELETON 8 (type)
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 4 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 4
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 4
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 4 (type)
- packages/services/src/git/git.ts 55 SKELETON 3 (type)
- packages/services/src/commands/commands.ts 28 SKELETON 2 (type)
- packages/services/src/mcp-sync/mcpSync.ts 47 SKELETON 2 (type)
- packages/services/src/plugin-sync/pluginSync.ts 44 SKELETON 2 (type)
- packages/services/src/plugins/pluginManagement.ts 121 SKELETON 2 (type)
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 2 (type)
- packages/services/src/skill-sync/skillSync.ts 30 SKELETON 2 (type)
- packages/services/src/skills/skills.ts 48 SKELETON 2 (type)
- packages/services/src/window-controller/windowController.ts 84 SKELETON 2 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 2 (type)
- packages/services/src/zcode-session/zcodeSession.ts 172 SKELETON 2 (type)

### Sidebar

SCREEN files 63, lines 18692. Base modules: direct 17 (PORTED 12), closure 128 (PORTED 92).

Largest SCREEN files (lines):

- packages/ui/src/WorkspaceGroupedTasksSection.tsx 1749
- packages/ui/src/WorkspaceSidebarItem.tsx 1207
- packages/ui/src/TaskListItem.tsx 941
- packages/ui/src/WorkspaceTimelineTasksSection.tsx 925
- packages/ui/src/workspace-file-tree/WorkspaceFileTree.tsx 804
- packages/ui/src/project-sidebar/grouped/group-item.tsx 793
- packages/ui/src/WorkspacePinnedTasksSection.tsx 764
- packages/ui/src/workspace-grouped-tasks/group-item.tsx 761
- packages/ui/src/project-sidebar/ProjectEditor.tsx 723
- packages/ui/src/workspace-grouped-tasks/task-row.tsx 533
- packages/ui/src/project-sidebar/grouped/task-row.tsx 529
- packages/ui/src/TaskList.tsx 524
- packages/ui/src/project-sidebar/TaskGroupedView.tsx 507
- packages/ui/src/WorkspaceSidebarFooterUsageSummary.tsx 484
- packages/ui/src/WorkspaceSidebarFooter.tsx 483
- the other 48 files together 6965

DIRECT, needed and not PORTED (5): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/project-storage/contract.ts 112 SKELETON 16 (type)
- packages/services/src/remote-projects/contract.ts 73 SKELETON 6 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 6 (type)
- packages/services/src/project/contract.ts 60 SKELETON 3 (type)
- packages/services/src/task-groups/contract.ts 50 SKELETON 3 (type)

CLOSURE, needed and not PORTED (36): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 52 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 52 (type)
- packages/services/src/session/zcodeTaskListTypes.ts 123 SKELETON 45 (type)
- packages/rpc/src/foundation.ts 260 OUTSIDE-LEDGER 41
- packages/rpc/src/channels.shared.ts 67 OUTSIDE-LEDGER 38 (type)
- packages/rpc/src/proxy-channel.ts 213 OUTSIDE-LEDGER 38
- packages/services/src/accessor.ts 127 SKELETON 38 (type)
- packages/services/src/session/zcodeTaskService.ts 808 SKELETON 35 (type)
- packages/services/src/zcode-agent/zcodeAgent.ts 1031 SKELETON 33
- packages/services/src/project-storage/contract.ts 112 SKELETON 27
- packages/services/src/task-groups/contract.ts 50 SKELETON 27 (type)
- packages/services/src/window-controller/windowController.ts 84 SKELETON 22 (type)
- packages/services/src/fileWatcher/fileWatcher.ts 25 SKELETON 20 (type)
- packages/services/src/source-server-management/sourceServerManagement.ts 75 SKELETON 20 (type)
- packages/rpc/src/serialization.ts 291 OUTSIDE-LEDGER 19 (type)
- packages/services/src/coding-plan-subscription/codingPlanSubscription.ts 130 OUTSIDE-LEDGER 19 (type)
- packages/services/src/feedback/feedback.ts 67 SKELETON 19 (type)
- packages/services/src/index.ts 416 SKELETON 19 (type)
- packages/services/src/project-catalog/selection-id.ts 4 SKELETON 19 (type)
- packages/services/src/project/contract.ts 60 SKELETON 19 (type)
- and 16 more

### Resources

SCREEN files 7, lines 1272. Base modules: direct 4 (PORTED 4), closure 7 (PORTED 5).

Largest SCREEN files (lines):

- packages/ui/src/resource-manager/ResourceManagerApp.tsx 269
- packages/ui/src/resource-manager/storage/StorageSection.tsx 248
- packages/ui/src/resource-manager/resourceUsageParts.tsx 198
- packages/ui/src/resource-manager/NetworkSection.tsx 176
- packages/ui/src/resource-manager/storage/StorageCategoryDetail.tsx 149
- packages/ui/src/resource-manager/storage/StorageDiskCard.tsx 136
- packages/ui/src/resource-manager/storage/StorageCategoryList.tsx 96

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (2): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 6 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 6 (type)

### Bots

SCREEN files 8, lines 2543. Base modules: direct 2 (PORTED 2), closure 9 (PORTED 6).

Largest SCREEN files (lines):

- packages/ui/src/BotsDialog.tsx 1264
- packages/ui/src/BotsDialog/ProviderSettingsCard.tsx 511
- packages/ui/src/BotsDialog/BotSummaryCard.tsx 223
- packages/ui/src/BotsDialog/AstrBotSettingsCard.tsx 146
- packages/ui/src/BotsDialog/shared.tsx 136
- packages/ui/src/BotsDialog/WorkspaceAccessCard.tsx 124
- packages/ui/src/BotsDialog/BoundGroupsCard.tsx 108
- packages/ui/src/BotsDialog/PrivateDeliveryRetry.tsx 31

DIRECT: no needed base module is other than PORTED.

CLOSURE, needed and not PORTED (3): module, lines, where, screen files of the area; `(type)` = only type imports need it.

- packages/services/src/broadcast/broadcast.ts 54 SKELETON 7 (type)
- packages/services/src/setting/setting.ts 27 SKELETON 7 (type)
- packages/services/src/accessor.ts 127 SKELETON 5 (type)

## (d) What these numbers are not

- A screen file is counted whole, markup and class names included.
- An import says that a module is needed, not how much of it. The closure takes a
  GUI file's every import, also those a screen never reaches: it is an upper bound.
- A type-only import needs a type and no behaviour; the tables show both ways.
- PORTED means only that the module's Rust file has more than one line; some are
  partial by their own header. No Rust file was read for this.
- A service is reached through an interface (often a type-only import of
  @zcode/services); the implementation behind it is NOT in these edges.
- The base modules' own imports are not followed; the ledger's wave order holds them.
- External packages (react, icons, radix) are not counted.

## (e) The services the screens use, and the size of their implementations

Commands (after areas.awk):

    tcc -Wall -Werror -run L/svc.c ROOT lanes/t24/tools/pkg.jq L/gui.tsv \
        lanes/t24/census.tsv R/ledger/port.tsv L
    awk -F'\t' -v out=L/AREA-NEEDS.md -v need=L/service-need.tsv -f L/svc.awk L/gui.tsv \
        L/gui-edges.tsv L/service-use.tsv L/service-names.tsv L/service-dirs.tsv lanes/t24/gaps.tsv

HOW A GUI FILE ASKS FOR A SERVICE (read in services/src/accessor.ts and ui hooks):
an object of type IServiceAccessor, got by useServices() (a React context) or by a
workspace variant (useWorkspaceServices, ...) or handed in; the service is the FIELD
name (services.gitService), and each field is typed by a contract I...Service. A use
is: the field name, the contract type, a use<Field> hook, or an imported
I...Service of packages/services, in code (not in comments or strings).
A service's size is that of its whole directory under packages/services/src (non-test,
lanes/t24/census.tsv), found from the file that declares the contract. This is an
approximation: an implementation may import other directories, and one directory may
hold several services. `no row` = lines that no ledger row holds.

### Per area (closure over the GUI's own files from the area's screens)

| area | services | directories | lines | lines in no ledger row |
|---|---|---|---|---|
| Boot | 45 | 43 | 109821 | 109821 |
| Shell | 39 | 37 | 101391 | 101391 |
| Settings | 39 | 37 | 99493 | 99493 |
| Chat | 33 | 32 | 95458 | 95458 |
| Side panes | 32 | 31 | 93529 | 93529 |
| Workflows | 30 | 29 | 92096 | 92096 |
| Sidebar | 26 | 26 | 86342 | 86342 |
| Composer | 26 | 25 | 84635 | 84635 |
| Remote | 24 | 24 | 77015 | 77015 |
| Automations | 21 | 19 | 74733 | 74733 |
| Header | 18 | 18 | 72718 | 72718 |
| Plugin store | 19 | 19 | 51114 | 51114 |
| Unknown | 9 | 9 | 47359 | 47359 |
| Dialogs | 7 | 7 | 31118 | 31118 |
| Tool calls | 6 | 6 | 26966 | 26966 |
| Bots | 3 | 3 | 21309 | 21309 |
| Shared | 3 | 3 | 2438 | 2438 |
| Resources | 2 | 2 | 1101 | 1101 |

- Boot (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, conversation-share 6520, model-provider 5355, git 4778, usage-stats 3972, oauth 3193, settings-sync 2473, cua-permission-broker 2027, subagents 2023, feedback 1903, coding-plan-subscription 1848, plugin-sync 1549, skills 1400, terminal 1339, file 1337, orcarouter 1267, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, hooks 679, task-groups 542, memory 513, plugins 508, onboarding 487, gen-ui 380, source-server-workspace 349, broadcast 319, credential 305, fileWatcher 172, client-config 110, media-preview 94, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Shell (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, conversation-share 6520, model-provider 5355, git 4778, usage-stats 3972, cua-permission-broker 2027, subagents 2023, feedback 1903, coding-plan-subscription 1848, plugin-sync 1549, skills 1400, terminal 1339, file 1337, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, onboarding 487, gen-ui 380, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, media-preview 94, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Settings (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, model-provider 5355, git 4778, usage-stats 3972, oauth 3193, settings-sync 2473, cua-permission-broker 2027, subagents 2023, coding-plan-subscription 1848, plugin-sync 1549, skills 1400, file 1337, orcarouter 1267, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, hooks 679, task-groups 542, memory 513, plugins 508, onboarding 487, source-server-workspace 349, broadcast 319, credential 305, fileWatcher 172, client-config 110, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Chat (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, conversation-share 6520, model-provider 5355, git 4778, usage-stats 3972, cua-permission-broker 2027, subagents 2023, coding-plan-subscription 1848, plugin-sync 1549, file 1337, system 1244, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, onboarding 487, gen-ui 380, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Side panes (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, conversation-share 6520, model-provider 5355, git 4778, usage-stats 3972, cua-permission-broker 2027, subagents 2023, coding-plan-subscription 1848, terminal 1339, file 1337, system 1244, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, onboarding 487, gen-ui 380, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, media-preview 94, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Workflows (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, conversation-share 6520, model-provider 5355, git 4778, usage-stats 3972, cua-permission-broker 2027, subagents 2023, coding-plan-subscription 1848, file 1337, system 1244, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, onboarding 487, gen-ui 380, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Sidebar (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, model-provider 5355, git 4778, usage-stats 3972, coding-plan-subscription 1848, plugin-sync 1549, skills 1400, file 1337, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, source-server-workspace 349, broadcast 319, fileWatcher 172, window-controller 84, source-server-management 75, window-project-directory 61
- Composer (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, model-provider 5355, git 4778, usage-stats 3972, cua-permission-broker 2027, subagents 2023, coding-plan-subscription 1848, file 1337, system 1244, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, prompt-attachment-transfer 92, window-controller 84, source-server-management 75, window-project-directory 61
- Remote (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, git 4778, coding-plan-subscription 1848, plugin-sync 1549, skills 1400, file 1337, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, source-server-workspace 349, broadcast 319, fileWatcher 172, window-controller 84, source-server-management 75, window-project-directory 61
- Automations (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, model-provider 5355, git 4778, coding-plan-subscription 1848, file 1337, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, source-server-workspace 349, broadcast 319, fileWatcher 172, window-controller 84, source-server-management 75, client-scenes 74, window-project-directory 61
- Header (directory, lines in no row): zcode-agent 21997, bots 20208, session 14450, git 4778, plugin-sync 1549, skills 1400, file 1337, system 1244, commands 1197, skill-sync 940, mcp-sync 873, zcode-session 867, setting 782, plugins 508, broadcast 319, client-config 110, window-controller 84, source-server-management 75
- Plugin store (directory, lines in no row): zcode-agent 21997, session 14450, git 4778, coding-plan-subscription 1848, skills 1400, file 1337, zcode-session 867, setting 782, remote-projects 746, project 689, task-groups 542, plugins 508, source-server-workspace 349, broadcast 319, fileWatcher 172, client-config 110, window-controller 84, source-server-management 75, window-project-directory 61
- Unknown (directory, lines in no row): zcode-agent 21997, bots 20208, subagents 2023, file 1337, setting 782, plugins 508, broadcast 319, client-config 110, source-server-management 75
- Dialogs (directory, lines in no row): zcode-agent 21997, model-provider 5355, file 1337, system 1244, setting 782, broadcast 319, window-controller 84
- Tool calls (directory, lines in no row): zcode-agent 21997, subagents 2023, file 1337, setting 782, plugins 508, broadcast 319
- Bots (directory, lines in no row): bots 20208, setting 782, broadcast 319
- Shared (directory, lines in no row): file 1337, setting 782, broadcast 319
- Resources (directory, lines in no row): setting 782, broadcast 319

### All services, by the number of GUI files that use them

GUI files = SCREEN, LOGIC, ACCOUNT-TIED files of all five GUI packages; the hosts
that BUILD the accessor (client, desktop, server) are among them, so `in ui` is the
better measure of consumers.

| service | directory | files | lines | no row | banned | GUI files | in ui | screens that name it | areas (closure) |
|---|---|---|---|---|---|---|---|---|---|
| IZCodeAgentService | zcode-agent | 37 | 21997 | 21997 | 0 | 55 | 45 | 15 | 15 |
| IZCodeTaskService | session | 46 | 14450 | 14450 | 0 | 38 | 35 | 9 | 12 |
| IFileService | file | 5 | 1337 | 1337 | 0 | 29 | 24 | 12 | 16 |
| IZCodeSessionService | zcode-session | 5 | 867 | 867 | 0 | 22 | 19 | 9 | 12 |
| IBroadcastService | broadcast | 2 | 319 | 319 | 0 | 20 | 17 | 3 | 18 |
| IProjectService | project | 6 | 689 | 689 | 0 | 20 | 17 | 7 | 11 |
| IPluginManagementService | plugins | 6 | 508 | 508 | 0 | 19 | 16 | 10 | 13 |
| IProviderSettingsService | model-provider | 29 | 5355 | 5355 | 2 | 19 | 16 | 3 | 9 |
| ISettingService | setting | 6 | 782 | 782 | 0 | 18 | 15 | 3 | 18 |
| IRemoteProjectService | remote-projects | 7 | 746 | 746 | 0 | 16 | 14 | 6 | 11 |
| ISourceServerManagementService | source-server-management | 1 | 75 | 75 | 0 | 16 | 13 | 5 | 13 |
| IUsageStatsService | usage-stats | 12 | 3972 | 3972 | 5 | 16 | 14 | 1 | 8 |
| IModelSelectionService | model-provider | 29 | 5355 | 5355 | 2 | 15 | 11 | 6 | 9 |
| IBotsService | bots | 46 | 20208 | 20208 | 7 | 14 | 9 | 3 | 13 |
| ICodingPlanSubscriptionService | coding-plan-subscription | 4 | 1848 | 1848 | 2 | 13 | 11 | 1 | 11 |
| IFeedbackService | feedback | 6 | 1903 | 1903 | 0 | 13 | 12 | 3 | 2 |
| IMcpSyncService | mcp-sync | 2 | 873 | 873 | 0 | 13 | 10 | 8 | 7 |
| ISkillsService | skills | 3 | 1400 | 1400 | 0 | 13 | 10 | 6 | 7 |
| IFileWatcherService | fileWatcher | 2 | 172 | 172 | 0 | 11 | 8 | 2 | 11 |
| IGitService | git | 15 | 4778 | 4778 | 0 | 11 | 8 | 3 | 12 |
| IOAuthService | oauth | 15 | 3193 | 3193 | 4 | 11 | 9 | 1 | 2 |
| IPluginSyncService | plugin-sync | 4 | 1549 | 1549 | 0 | 11 | 8 | 8 | 7 |
| ISkillSyncService | skill-sync | 5 | 940 | 940 | 0 | 11 | 8 | 8 | 7 |
| ICommandsService | commands | 3 | 1197 | 1197 | 0 | 10 | 7 | 4 | 6 |
| ISystemService | system | 4 | 1244 | 1244 | 0 | 10 | 7 | 3 | 11 |
| ISettingsSyncService | settings-sync | 3 | 2473 | 2473 | 0 | 9 | 7 | 5 | 2 |
| IWindowControllerService | window-controller | 1 | 84 | 84 | 0 | 9 | 8 | 1 | 13 |
| IClientScenesService | client-scenes | 2 | 74 | 74 | 0 | 8 | 6 | 2 | 7 |
| ICredentialService | credential | 3 | 305 | 305 | 0 | 8 | 4 | 1 | 2 |
| IOnboardingRecordService | onboarding | 3 | 487 | 487 | 0 | 8 | 6 | 4 | 6 |
| IConversationShareService | conversation-share | 11 | 6520 | 6520 | 0 | 6 | 2 | 1 | 5 |
| ICuaPermissionService | cua-permission-broker | 11 | 2027 | 2027 | 0 | 6 | 5 | 1 | 7 |
| IHooksService | hooks | 5 | 679 | 679 | 0 | 6 | 3 | 1 | 2 |
| IOffPeakTaskService | session | 46 | 14450 | 14450 | 0 | 6 | 5 | 2 | 4 |
| ISubagentsService | subagents | 7 | 2023 | 2023 | 0 | 6 | 4 | 1 | 9 |
| IMediaPreviewService | media-preview | 1 | 94 | 94 | 0 | 5 | 1 | 1 | 3 |
| IPluginsService | plugins | 6 | 508 | 508 | 0 | 5 | 2 | 0 | 0 |
| ISourceServerWorkspaceService | source-server-workspace | 3 | 349 | 349 | 0 | 5 | 1 | 0 | 11 |
| ITaskGroupService | task-groups | 6 | 542 | 542 | 0 | 5 | 3 | 1 | 11 |
| ITerminalService | terminal | 5 | 1339 | 1339 | 0 | 5 | 2 | 1 | 3 |
| IClientConfigService | client-config | 2 | 110 | 110 | 0 | 4 | 2 | 0 | 10 |
| IGenUiService | gen-ui | 9 | 380 | 380 | 0 | 4 | 1 | 0 | 5 |
| IMemoryService | memory | 4 | 513 | 513 | 0 | 4 | 2 | 2 | 2 |
| IPromptAttachmentTransferService | prompt-attachment-transfer | 2 | 92 | 92 | 0 | 4 | 1 | 0 | 6 |
| IProviderProvisioningTargetService | model-provider | 29 | 5355 | 5355 | 2 | 4 | 0 | 0 | 0 |
| WindowProjectDirectoryServices | window-project-directory | 4 | 61 | 61 | 0 | 4 | 1 | 0 | 11 |
| ICloudContentService | cloud-content | 3 | 480 | 480 | 0 | 3 | 2 | 0 | 0 |
| IGitCheckpointService | git | 15 | 4778 | 4778 | 0 | 3 | 0 | 0 | 0 |
| IMarketingTouchService | marketing-touch | 3 | 214 | 214 | 0 | 3 | 2 | 0 | 0 |
| IOrcaRouterService | orcarouter | 7 | 1267 | 1267 | 0 | 3 | 2 | 2 | 2 |
| IOutputStyleService | output-style | 3 | 317 | 317 | 0 | 2 | 0 | 0 | 0 |
| IPluginUiBridgeService | plugin-ui-bridge | 10 | 789 | 789 | 0 | 2 | 1 | 0 | 0 |
| IHighspeedCardService | highspeed | 4 | 779 | 779 | 0 | 1 | 0 | 0 | 0 |
| IPluginUiAppToolsService | plugin-ui-bridge | 10 | 789 | 789 | 0 | 1 | 0 | 0 | 0 |
| IPluginUiSamplingService | plugin-ui-bridge | 10 | 789 | 789 | 0 | 1 | 0 | 0 | 0 |
| IWindowProjectChangesService | window-project-directory | 4 | 61 | 61 | 0 | 1 | 0 | 0 | 0 |
| IWindowProjectService | window-project-directory | 4 | 61 | 61 | 0 | 1 | 0 | 0 | 0 |
| IWindowRemoteProjectService | window-project-directory | 4 | 61 | 61 | 0 | 1 | 0 | 0 | 0 |

### The three sums

| directories of packages/services/src | directories | files | lines | lines in no row | banned files (lines) |
|---|---|---|---|---|---|
| holding a service that some screen uses (closure) | 43 | 360 | 109821 | 109821 | 20 (10605) |
| holding only services that NO screen uses | 5 | 23 | 2579 | 2579 | 0 (0) |
| holding no service contract (helpers, wiring) | 19 | 103 | 15050 | 13758 | 3 (449) |

The files t24 found through a barrel only, behind services/src/node.ts (rows of gaps.tsv, class barrel-only, chain holds node.ts): 436. Of them in directories of a screen-used service: 319 files, 98438 lines; of unused services: 20, 2518; in directories without a contract: 71, 12681; outside packages/services: 26.

Services that no screen uses (13): ICloudContentService, IMarketingTouchService, IGitCheckpointService, IHighspeedCardService, IPluginUiBridgeService, IPluginUiSamplingService, IPluginUiAppToolsService, IPluginsService, IOutputStyleService, IProviderProvisioningTargetService, IWindowProjectService, IWindowRemoteProjectService, IWindowProjectChangesService.
