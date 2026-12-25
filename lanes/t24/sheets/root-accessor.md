# Port sheet: (root)/accessor.ts (file layer 5)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 1, lines: 127 (service-order.tsv gives the node 127 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 47 skeleton files (crates/zc-services/src/bots/bots.rs, crates/zc-services/src/broadcast/broadcast.rs, crates/zc-services/src/client_config/client_config.rs, crates/zc-services/src/client_scenes/client_scenes.rs, crates/zc-services/src/cloud_content/cloud_content.rs, crates/zc-services/src/commands/commands.rs, crates/zc-services/src/cua_permission_broker/cua_permission_service.rs, crates/zc-services/src/feedback/feedback.rs, crates/zc-services/src/file/file.rs, crates/zc-services/src/file_watcher/file_watcher.rs, crates/zc-services/src/gen_ui/contract.rs, crates/zc-services/src/git/git.rs, crates/zc-services/src/git/git_checkpoint.rs, crates/zc-services/src/highspeed/highspeed_card.rs, crates/zc-services/src/hooks/hooks.rs, crates/zc-services/src/marketing_touch/marketing_touch.rs, crates/zc-services/src/mcp_sync/mcp_sync.rs, crates/zc-services/src/media_preview/media_preview.rs, crates/zc-services/src/memory/memory.rs, crates/zc-services/src/model_provider/provider_facade_services.rs, crates/zc-services/src/onboarding/onboarding_record.rs, crates/zc-services/src/orcarouter/service.rs, crates/zc-services/src/output_style/output_style.rs, crates/zc-services/src/plugin_sync/plugin_sync.rs, crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs, crates/zc-services/src/plugin_ui_bridge/contract.rs, crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs, crates/zc-services/src/plugins/plugin_management.rs, crates/zc-services/src/plugins/plugins.rs, crates/zc-services/src/project/contract.rs, crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer.rs, crates/zc-services/src/remote_projects/contract.rs, crates/zc-services/src/session/off_peak_task.rs, crates/zc-services/src/session/zcode_task_service.rs, crates/zc-services/src/setting/setting.rs, crates/zc-services/src/settings_sync/settings_sync.rs, crates/zc-services/src/skill_sync/skill_sync.rs, crates/zc-services/src/skills/skills.rs, crates/zc-services/src/source_server_management/source_server_management.rs, crates/zc-services/src/source_server_workspace/source_server_workspace.rs, and 7 more); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 0.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/accessor.ts (file layer 5)

## packages/services/src/accessor.ts

(a) 127 lines; ledger id 2225; Rust file crates/zc-services/src/accessor.rs (skeleton)

(b) exports (kind name line):
- interface IServiceAccessor 59

(c) leans on:
- packages/services/src/bots/bots.ts -> crates/zc-services/src/bots/bots.rs [skeleton]: type IBotsService
- packages/services/src/broadcast/broadcast.ts -> crates/zc-services/src/broadcast/broadcast.rs [skeleton]: type IBroadcastService
- packages/services/src/client-config/clientConfig.ts -> crates/zc-services/src/client_config/client_config.rs [skeleton]: type IClientConfigService
- packages/services/src/client-scenes/clientScenes.ts -> crates/zc-services/src/client_scenes/client_scenes.rs [skeleton]: type IClientScenesService
- packages/services/src/cloud-content/cloudContent.ts -> crates/zc-services/src/cloud_content/cloud_content.rs [skeleton]: type ICloudContentService
- NO LEDGER ROW: packages/services/src/coding-plan-subscription/codingPlanSubscription.ts: type ICodingPlanSubscriptionService
- packages/services/src/commands/commands.ts -> crates/zc-services/src/commands/commands.rs [skeleton]: type ICommandsService
- NO LEDGER ROW: packages/services/src/conversation-share/conversationShare.ts: type IConversationShareService
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/services/src/cua-permission-broker/cuaPermissionService.ts -> crates/zc-services/src/cua_permission_broker/cua_permission_service.rs [skeleton]: type ICuaPermissionService
- packages/services/src/feedback/feedback.ts -> crates/zc-services/src/feedback/feedback.rs [skeleton]: type IFeedbackService
- packages/services/src/file/file.ts -> crates/zc-services/src/file/file.rs [skeleton]: type IFileService
- packages/services/src/fileWatcher/fileWatcher.ts -> crates/zc-services/src/file_watcher/file_watcher.rs [skeleton]: type IFileWatcherService
- packages/services/src/gen-ui/contract.ts -> crates/zc-services/src/gen_ui/contract.rs [skeleton]: type IGenUiService
- packages/services/src/git/git.ts -> crates/zc-services/src/git/git.rs [skeleton]: type IGitService
- packages/services/src/git/gitCheckpoint.ts -> crates/zc-services/src/git/git_checkpoint.rs [skeleton]: type IGitCheckpointService
- packages/services/src/highspeed/highspeedCard.ts -> crates/zc-services/src/highspeed/highspeed_card.rs [skeleton]: type IHighspeedCardService
- packages/services/src/hooks/hooks.ts -> crates/zc-services/src/hooks/hooks.rs [skeleton]: type IHooksService
- packages/services/src/marketing-touch/marketingTouch.ts -> crates/zc-services/src/marketing_touch/marketing_touch.rs [skeleton]: type IMarketingTouchService
- packages/services/src/mcp-sync/mcpSync.ts -> crates/zc-services/src/mcp_sync/mcp_sync.rs [skeleton]: type IMcpSyncService
- packages/services/src/media-preview/mediaPreview.ts -> crates/zc-services/src/media_preview/media_preview.rs [skeleton]: type IMediaPreviewService
- packages/services/src/memory/memory.ts -> crates/zc-services/src/memory/memory.rs [skeleton]: type IMemoryService
- packages/services/src/model-provider/providerFacadeServices.ts -> crates/zc-services/src/model_provider/provider_facade_services.rs [skeleton]: type IModelSelectionService, type IProviderSettingsService
- NO LEDGER ROW: packages/services/src/oauth/oauth.ts: type IOAuthService
- packages/services/src/onboarding/onboardingRecord.ts -> crates/zc-services/src/onboarding/onboarding_record.rs [skeleton]: type IOnboardingRecordService
- packages/services/src/orcarouter/service.ts -> crates/zc-services/src/orcarouter/service.rs [skeleton]: type IOrcaRouterService
- packages/services/src/output-style/outputStyle.ts -> crates/zc-services/src/output_style/output_style.rs [skeleton]: type IOutputStyleService
- packages/services/src/plugin-sync/pluginSync.ts -> crates/zc-services/src/plugin_sync/plugin_sync.rs [skeleton]: type IPluginSyncService
- packages/services/src/plugin-ui-bridge/appToolsContract.ts -> crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs [skeleton]: type IPluginUiAppToolsService
- packages/services/src/plugin-ui-bridge/contract.ts -> crates/zc-services/src/plugin_ui_bridge/contract.rs [skeleton]: type IPluginUiBridgeService
- packages/services/src/plugin-ui-bridge/samplingContract.ts -> crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs [skeleton]: type IPluginUiSamplingService
- packages/services/src/plugins/pluginManagement.ts -> crates/zc-services/src/plugins/plugin_management.rs [skeleton]: type IPluginManagementService
- packages/services/src/plugins/plugins.ts -> crates/zc-services/src/plugins/plugins.rs [skeleton]: type IPluginsService
- packages/services/src/project/contract.ts -> crates/zc-services/src/project/contract.rs [skeleton]: type IProjectService
- packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts -> crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer.rs [skeleton]: type IPromptAttachmentTransferService
- packages/services/src/remote-projects/contract.ts -> crates/zc-services/src/remote_projects/contract.rs [skeleton]: type IRemoteProjectService
- packages/services/src/session/offPeakTask.ts -> crates/zc-services/src/session/off_peak_task.rs [skeleton]: IOffPeakTaskService
- packages/services/src/session/zcodeTaskService.ts -> crates/zc-services/src/session/zcode_task_service.rs [skeleton]: type IZCodeTaskService
- packages/services/src/setting/setting.ts -> crates/zc-services/src/setting/setting.rs [skeleton]: type ISettingService
- packages/services/src/settings-sync/settingsSync.ts -> crates/zc-services/src/settings_sync/settings_sync.rs [skeleton]: type ISettingsSyncService
- packages/services/src/skill-sync/skillSync.ts -> crates/zc-services/src/skill_sync/skill_sync.rs [skeleton]: type ISkillSyncService
- packages/services/src/skills/skills.ts -> crates/zc-services/src/skills/skills.rs [skeleton]: type ISkillsService
- packages/services/src/source-server-management/sourceServerManagement.ts -> crates/zc-services/src/source_server_management/source_server_management.rs [skeleton]: type ISourceServerManagementService
- packages/services/src/source-server-workspace/sourceServerWorkspace.ts -> crates/zc-services/src/source_server_workspace/source_server_workspace.rs [skeleton]: type ISourceServerWorkspaceService
- packages/services/src/subagents/subagents.ts -> crates/zc-services/src/subagents/subagents.rs [skeleton]: type ISubagentsService
- packages/services/src/system/system.ts -> crates/zc-services/src/system/system.rs [skeleton]: type ISystemService
- packages/services/src/task-groups/contract.ts -> crates/zc-services/src/task_groups/contract.rs [skeleton]: type ITaskGroupService
- packages/services/src/terminal/terminal.ts -> crates/zc-services/src/terminal/terminal.rs [skeleton]: type ITerminalService
- NO LEDGER ROW: packages/services/src/usage-stats/usageStats.ts: type IUsageStatsService
- packages/services/src/window-controller/windowController.ts -> crates/zc-services/src/window_controller/window_controller.rs [skeleton]: type IWindowControllerService
- NO LEDGER ROW: packages/services/src/window-project-directory/contract.ts: type WindowProjectDirectoryServices
- packages/services/src/zcode-agent/zcodeAgent.ts -> crates/zc-services/src/zcode_agent/zcode_agent.rs [skeleton]: type IZCodeAgentService
- packages/services/src/zcode-session/zcodeSession.ts -> crates/zc-services/src/zcode_session/zcode_session.rs [skeleton]: type IZCodeSessionService

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteConversationShareWiring.test.ts, 76, 4
- packages/desktop/test/remoteGenUiRouting.test.ts, 111, 3
- packages/desktop/test/remoteWorkspaceSessionServices.test.ts, 206, 5
- packages/desktop/test/sourceServerConnectionManager.test.ts, 3014, 63
- packages/desktop/test/sourceServerUpdateCancellation.test.ts, 478, 11
- packages/ui/src/workspace-config-catalog/hook/contract.test.ts, 101, 3
- packages/ui/src/workspace-config-catalog/targets/contract.test.ts, 92, 2
- packages/ui/test/agentToolCallBlock.test.ts, 1419, 18
- packages/ui/test/appUsagePanel.test.ts, 277, 4
- packages/ui/test/groupedTaskViewStreamingStability.test.ts, 526, 3
- packages/ui/test/memorySettingsLocalImageService.test.ts, 55, 1
- packages/ui/test/planGuidanceToolCallBlock.test.ts, 127, 1
- packages/ui/test/pluginUiBackground.test.ts, 103, 4
- packages/ui/test/pluginUiRetainedLifecycle.test.ts, 169, 3
- packages/ui/test/projectFileMentionRoots.test.ts, 171, 9
- packages/ui/test/projectSessionMentionEntries.test.ts, 145, 5
- packages/ui/test/reasoningLayout.test.ts, 308, 13
- packages/ui/test/rootAccountRefreshLifecycle.test.ts, 69, 1
- packages/ui/test/rootWorkspaceSettingsLayerServices.test.ts, 65, 1
- packages/ui/test/sessionsIndexRegistry.test.ts, 469, 11
- packages/ui/test/sessionsIndexRegistryEndpointMismatch.test.ts, 145, 4
- packages/ui/test/sshDialogDirectorySelection.test.ts, 337, 2
- packages/ui/test/switchModeToolCallBlock.test.ts, 134, 1
- packages/ui/test/terminalPanelState.test.ts, 182, 8
- packages/ui/test/usageStatsAccessRefresh.test.ts, 243, 4
- packages/ui/test/useGlobalTaskListRemoteConnectionGeneration.test.ts, 125, 1
- packages/ui/test/useGlobalTaskListRemoteSessionsIndex.test.ts, 1393, 9
- packages/ui/test/useGlobalTaskListSessionsIndex.test.ts, 448, 6
- packages/ui/test/useGroupedTaskView.test.ts, 1114, 40
- packages/ui/test/useSessionDebug.test.ts, 82, 3
- packages/ui/test/useWorkspaceHomePath.test.ts, 84, 2
- packages/ui/test/useWorkspaceServices.test.ts, 1083, 56
- packages/ui/test/useWorkspaceTaskListsMembershipEvents.test.ts, 818, 4
- packages/ui/test/useWorkspaceTaskNavigation.test.ts, 388, 6
- packages/ui/test/v4ConversationRemoteReadiness.test.ts, 516, 7
- packages/ui/test/workspaceConnectionRegistry.test.ts, 598, 13
- packages/ui/test/workspaceFileTreeData.test.ts, 828, 12
- packages/ui/test/workspaceServiceResolver.test.ts, 72, 3
- packages/ui/test/workspaceSidebarFooterUsageSummaryEntitlement.test.ts, 250, 5
- packages/ui/test/workspaceStartupRpcEffects.test.ts, 257, 2
- packages/web/test/webRemoteControlWorkspaceBridgeSession.test.ts, 143, 4

(e) what it does to the world (calls):
- none counted
