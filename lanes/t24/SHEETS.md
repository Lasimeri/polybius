# The 67 service directories with ledger files: what can be ported today

Written by lanes/t24/tools/sheets.c (command in lanes/t24/STATUS.md). Sheets: lanes/t24/sheets/.

| directory | sheet | lowest file layer | files | lines | exported names | test cases | skeletons leaned on | no replacement |
|---|---|---|---|---|---|---|---|---|
| (root)/descriptors.ts | root-descriptors.md | 0 | 1 | 16 | 2 | 2 | 0 | - |
| (root)/memoryDiagnostics.ts | root-memoryDiagnostics.md | 0 | 1 | 26 | 3 | 4 | 0 | - |
| (root)/paths.ts | root-paths.md | 0 | 1 | 297 | 23 | 370 | 0 | - |
| (root)/symlinkPointsToTarget.ts | root-symlinkPointsToTarget.md | 0 | 1 | 34 | 1 | 0 | 0 | - |
| data-root | data-root.md | 0 | 5 | 915 | 33 | 23 | 0 | - |
| fs | fs.md | 0 | 2 | 530 | 21 | 22 | 0 | - |
| process | process.md | 0 | 10 | 2254 | 66 | 59 | 0 | - |
| providers | providers.md | 0 | 10 | 1253 | 28 | 52 | 0 | - |
| remote-sync | remote-sync.md | 0 | 1 | 35 | 2 | 0 | 0 | - |
| storage | storage.md | 0 | 14 | 1151 | 59 | 32 | 0 | - |
| task-facts | task-facts.md | 0 | 5 | 287 | 18 | 5 | 0 | - |
| device | device.md | 1 | 1 | 212 | 3 | 0 | 0 | - |
| logger | logger.md | 1 | 1 | 65 | 2 | 3 | 0 | - |
| (root)/nodeRequire.ts | root-nodeRequire.md | 0 | 1 | 16 | 1 | 0 | 0 | node:module |
| cua-permission-broker | cua-permission-broker.md | 0 | 11 | 2027 | 104 | 97 | 1 | - |
| file | file.md | 0 | 5 | 1337 | 28 | 40 | 1 | - |
| git | git.md | 0 | 15 | 4778 | 79 | 88 | 1 | - |
| hooks | hooks.md | 0 | 5 | 679 | 15 | 5 | 1 | - |
| plugin-ui-bridge | plugin-ui-bridge.md | 0 | 10 | 789 | 46 | 9 | 1 | - |
| runtime-tools | runtime-tools.md | 0 | 8 | 1213 | 35 | 45 | 0 | node-forge |
| startup-storage | startup-storage.md | 0 | 4 | 71 | 7 | 3 | 0 | node:util |
| system | system.md | 0 | 4 | 1244 | 4 | 10 | 1 | - |
| task-groups | task-groups.md | 0 | 6 | 542 | 24 | 20 | 1 | - |
| (root)/collection.ts | root-collection.md | 1 | 1 | 48 | 2 | 35 | 1 | - |
| broadcast | broadcast.md | 1 | 2 | 319 | 5 | 123 | 1 | - |
| client-config | client-config.md | 1 | 2 | 110 | 2 | 0 | 1 | - |
| client-scenes | client-scenes.md | 1 | 2 | 74 | 7 | 28 | 1 | - |
| memory | memory.md | 1 | 4 | 513 | 13 | 23 | 1 | - |
| output-style | output-style.md | 1 | 3 | 317 | 4 | 0 | 1 | - |
| prompt-attachment-transfer | prompt-attachment-transfer.md | 1 | 2 | 92 | 6 | 30 | 1 | - |
| source-server-management | source-server-management.md | 1 | 1 | 75 | 2 | 5 | 1 | - |
| conversation-telemetry | conversation-telemetry.md | 4 | 1 | 28 | 3 | 0 | 1 | - |
| cloud-content | cloud-content.md | 0 | 3 | 480 | 5 | 21 | 2 | - |
| commands | commands.md | 0 | 3 | 1197 | 4 | 0 | 2 | - |
| gen-ui | gen-ui.md | 0 | 9 | 380 | 12 | 20 | 2 | - |
| marketing-touch | marketing-touch.md | 0 | 3 | 214 | 3 | 12 | 2 | - |
| onboarding | onboarding.md | 0 | 3 | 487 | 15 | 31 | 2 | - |
| orcarouter | orcarouter.md | 0 | 7 | 1267 | 80 | 51 | 2 | - |
| project | project.md | 0 | 6 | 689 | 30 | 66 | 2 | - |
| remote-projects | remote-projects.md | 0 | 7 | 746 | 24 | 54 | 2 | - |
| skills | skills.md | 0 | 3 | 1400 | 9 | 7 | 2 | - |
| fileWatcher | fileWatcher.md | 1 | 2 | 172 | 3 | 8 | 2 | - |
| highspeed | highspeed.md | 1 | 4 | 779 | 11 | 25 | 2 | - |
| mcp-sync | mcp-sync.md | 1 | 2 | 873 | 3 | 31 | 2 | - |
| source-server-workspace | source-server-workspace.md | 1 | 3 | 349 | 5 | 14 | 2 | - |
| media-preview | media-preview.md | 2 | 1 | 94 | 3 | 4 | 2 | - |
| plugins | plugins.md | 0 | 6 | 508 | 12 | 36 | 3 | - |
| project-catalog | project-catalog.md | 0 | 5 | 88 | 11 | 5 | 3 | - |
| setting | setting.md | 0 | 6 | 782 | 17 | 66 | 3 | - |
| subagents | subagents.md | 0 | 7 | 2023 | 18 | 22 | 2 | chokidar |
| window-controller | window-controller.md | 2 | 1 | 84 | 6 | 38 | 3 | - |
| bot-project-runtime | bot-project-runtime.md | 0 | 4 | 226 | 13 | 6 | 4 | - |
| plugin-sync | plugin-sync.md | 0 | 4 | 1549 | 10 | 0 | 2 | node:util, node:zlib |
| project-workspace-navigation | project-workspace-navigation.md | 0 | 4 | 175 | 12 | 7 | 4 | - |
| settings-sync | settings-sync.md | 0 | 3 | 2473 | 9 | 0 | 4 | - |
| terminal | terminal.md | 0 | 5 | 1339 | 15 | 31 | 4 | - |
| feedback | feedback.md | 0 | 6 | 1903 | 12 | 62 | 4 | node:stream/promises |
| model-provider | model-provider.md | 0 | 27 | 5136 | 157 | 184 | 5 | node:util |
| skill-sync | skill-sync.md | 0 | 5 | 940 | 10 | 22 | 3 | node:stream, node:util, node:zlib |
| zcode-session | zcode-session.md | 4 | 5 | 867 | 22 | 20 | 7 | - |
| project-storage | project-storage.md | 0 | 14 | 1363 | 50 | 227 | 9 | vitest |
| session | session.md | 0 | 46 | 14450 | 189 | 591 | 10 | node:module, node:readline |
| bots | bots.md | 0 | 39 | 15315 | 149 | 340 | 16 | - |
| zcode-agent | zcode-agent.md | 0 | 37 | 21997 | 218 | 504 | 29 | node:readline |
| (root)/accessor.ts | root-accessor.md | 5 | 1 | 127 | 1 | 357 | 47 | - |
| (root)/index.ts | root-index.md | 6 | 1 | 416 | 282 | 17 | 74 | - |
| (root)/node.ts | root-node.md | 8 | 1 | 3261 | 299 | 17 | 183 | node:util |

## Sums (by directory)

- Directories: 67; ledger files: 423; lines: 105496; exported names: 2367; test cases: 4029 (a test file is counted once per directory that it imports from).
- LINES THAT CAN BE PORTED TODAY (nothing missing): 7075, in 13 directories.
- LINES THAT WAIT ON A REPLACEMENT: 53922.
- LINES THAT WAIT ON A SKELETON: 97121.
- Of these, 52622 wait on both; 7075 + 53922 + 97121 - 52622 = 105496.
- By FILE instead of directory: 34455 lines are in files that wait on neither.

## What each skeleton file blocks

| skeleton | directories | their lines | of them blocked by this file alone (no other skeleton, no missing module) |
|---|---|---|---|
| crates/zc-services/src/accessor.rs | 1 | 416 | 0 |
| crates/zc-services/src/bot_project_runtime/contract.rs | 2 | 18576 | 0 |
| crates/zc-services/src/bot_project_runtime/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/bots/astrbot_bridge_port.rs | 1 | 3261 | 0 |
| crates/zc-services/src/bots/bots.rs | 3 | 3804 | 0 |
| crates/zc-services/src/bots/bots_delivery_log.rs | 1 | 3261 | 0 |
| crates/zc-services/src/bots/bots_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/bots/providers/astrbot_provider.rs | 1 | 3261 | 0 |
| crates/zc-services/src/bots/repo.rs | 1 | 3261 | 0 |
| crates/zc-services/src/broadcast/broadcast.rs | 4 | 19119 | 0 |
| crates/zc-services/src/broadcast/broadcast_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/client_config/client_config.rs | 3 | 3804 | 0 |
| crates/zc-services/src/client_config/client_config_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/client_scenes/client_scenes.rs | 3 | 3804 | 0 |
| crates/zc-services/src/client_scenes/client_scenes_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cloud_content/cloud_content.rs | 3 | 3804 | 0 |
| crates/zc-services/src/cloud_content/cloud_content_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cloud_content/content_bundle_cache.rs | 1 | 3261 | 0 |
| crates/zc-services/src/collection.rs | 2 | 3677 | 0 |
| crates/zc-services/src/commands/command_file_parser.rs | 1 | 2473 | 0 |
| crates/zc-services/src/commands/commands.rs | 3 | 3804 | 0 |
| crates/zc-services/src/commands/commands_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/conversation_telemetry/conversation_telemetry.rs | 1 | 416 | 0 |
| crates/zc-services/src/cua_permission_broker/cua_helper_installer.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cua_permission_broker/cua_permission_service.rs | 3 | 3804 | 0 |
| crates/zc-services/src/cua_permission_broker/cua_pip_session.rs | 2 | 3677 | 0 |
| crates/zc-services/src/cua_permission_broker/cua_pip_session_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cua_permission_broker/cua_standalone_status_launch.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cua_permission_broker/index.rs | 3 | 26125 | 0 |
| crates/zc-services/src/cua_permission_broker/stable_cua_transport.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cua_permission_broker/windows_cua_dev_helper_host.rs | 1 | 3261 | 0 |
| crates/zc-services/src/cua_permission_broker/windows_cua_dev_runtime.rs | 1 | 3261 | 0 |
| crates/zc-services/src/descriptors.rs | 44 | 91853 | 12944 |
| crates/zc-services/src/device/device_mid.rs | 1 | 3261 | 0 |
| crates/zc-services/src/feedback/feedback.rs | 3 | 3804 | 0 |
| crates/zc-services/src/feedback/feedback_log_archive.rs | 1 | 3261 | 0 |
| crates/zc-services/src/feedback/feedback_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/file/file.rs | 4 | 3898 | 0 |
| crates/zc-services/src/file/file_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/file/workspace_file_mention_filter.rs | 1 | 3261 | 0 |
| crates/zc-services/src/file_watcher/file_watcher.rs | 3 | 3804 | 0 |
| crates/zc-services/src/file_watcher/file_watcher_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/fs/atomic_file_utils.rs | 4 | 3672 | 0 |
| crates/zc-services/src/fs/fs_fault_injection.rs | 2 | 4043 | 0 |
| crates/zc-services/src/gen_ui/adapters/service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/gen_ui/contract.rs | 3 | 3804 | 0 |
| crates/zc-services/src/git/git.rs | 3 | 3804 | 0 |
| crates/zc-services/src/git/git_checkpoint.rs | 3 | 3804 | 0 |
| crates/zc-services/src/git/git_checkpoint_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/git/git_commit_message_generator.rs | 1 | 3261 | 0 |
| crates/zc-services/src/git/git_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/highspeed/highspeed_card.rs | 3 | 3804 | 0 |
| crates/zc-services/src/highspeed/highspeed_card_service.rs | 2 | 3677 | 0 |
| crates/zc-services/src/highspeed/highspeed_http_transport.rs | 2 | 3677 | 0 |
| crates/zc-services/src/highspeed/highspeed_mock_transport.rs | 2 | 3677 | 0 |
| crates/zc-services/src/hooks/hooks.rs | 3 | 3804 | 0 |
| crates/zc-services/src/hooks/hooks_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/marketing_touch/marketing_asset_registry.rs | 2 | 3741 | 0 |
| crates/zc-services/src/marketing_touch/marketing_touch.rs | 3 | 3804 | 0 |
| crates/zc-services/src/marketing_touch/marketing_touch_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/mcp_sync/mcp_sync.rs | 3 | 3804 | 0 |
| crates/zc-services/src/mcp_sync/mcp_sync_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/media_preview/media_preview.rs | 3 | 3804 | 0 |
| crates/zc-services/src/memory/memory.rs | 3 | 3804 | 0 |
| crates/zc-services/src/memory/memory_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/memory_diagnostics.rs | 5 | 39239 | 0 |
| crates/zc-services/src/model_provider/account_project_token_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_api_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_api_key_resolver.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_connection_resolver.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_credential_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_credential_store.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_invalidation.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_provider_request_auth_service.rs | 4 | 40124 | 0 |
| crates/zc-services/src/model_provider/account_provider_team_plan_request_key.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/account_request_auth_service.rs | 4 | 40124 | 0 |
| crates/zc-services/src/model_provider/legacy_personal_provider_config_importer.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/legacy_team_organization_resolver.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/legacy_z_code_config_provider_reader.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/off_peak_model_selection_view.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/provider_config_runtime.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/provider_facade_services.rs | 6 | 20612 | 0 |
| crates/zc-services/src/model_provider/provider_provisioning.rs | 2 | 3677 | 0 |
| crates/zc-services/src/model_provider/provider_provisioning_source.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/provider_provisioning_target.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/provider_runtime.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/provider_settings_connectivity.rs | 1 | 3261 | 0 |
| crates/zc-services/src/model_provider/zcode_builtin_remote_config.rs | 1 | 3261 | 0 |
| crates/zc-services/src/node_require.rs | 3 | 17152 | 0 |
| crates/zc-services/src/onboarding/local_usage_evidence.rs | 1 | 3261 | 0 |
| crates/zc-services/src/onboarding/onboarding_record.rs | 3 | 3804 | 0 |
| crates/zc-services/src/onboarding/onboarding_record_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/orcarouter/service.rs | 2 | 543 | 0 |
| crates/zc-services/src/output_style/output_style.rs | 3 | 3804 | 0 |
| crates/zc-services/src/output_style/output_style_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/plugin_sync/plugin_sync.rs | 3 | 3804 | 0 |
| crates/zc-services/src/plugin_sync/plugin_sync_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/plugin_ui_bridge/app_tools_contract.rs | 3 | 3804 | 0 |
| crates/zc-services/src/plugin_ui_bridge/contract.rs | 4 | 25801 | 0 |
| crates/zc-services/src/plugin_ui_bridge/instance_accounts.rs | 1 | 3261 | 0 |
| crates/zc-services/src/plugin_ui_bridge/plugin_ui_app_tools_service.rs | 2 | 3677 | 0 |
| crates/zc-services/src/plugin_ui_bridge/plugin_ui_bridge_service.rs | 2 | 3677 | 0 |
| crates/zc-services/src/plugin_ui_bridge/plugin_ui_sampling_service.rs | 2 | 3677 | 0 |
| crates/zc-services/src/plugin_ui_bridge/sampling_contract.rs | 4 | 25801 | 0 |
| crates/zc-services/src/plugins/installed_plugin_roots.rs | 2 | 2597 | 0 |
| crates/zc-services/src/plugins/plugin_management.rs | 3 | 3804 | 0 |
| crates/zc-services/src/plugins/plugin_management_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/plugins/plugins.rs | 3 | 3804 | 0 |
| crates/zc-services/src/plugins/plugins_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/process/process_resource_sampler.rs | 1 | 3261 | 0 |
| crates/zc-services/src/process/process_tree_snapshot.rs | 1 | 21997 | 0 |
| crates/zc-services/src/process/process_tree_snapshot_async.rs | 1 | 21997 | 0 |
| crates/zc-services/src/process/process_tree_terminator.rs | 1 | 21997 | 0 |
| crates/zc-services/src/process/process_tree_types.rs | 1 | 21997 | 0 |
| crates/zc-services/src/process/runtime_process_lifecycle.rs | 2 | 25258 | 0 |
| crates/zc-services/src/project/auto_archive_scheduler.rs | 1 | 3261 | 0 |
| crates/zc-services/src/project/contract.rs | 6 | 19382 | 0 |
| crates/zc-services/src/project/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/project/legacy_single_root.rs | 1 | 3261 | 0 |
| crates/zc-services/src/project_catalog/contract.rs | 2 | 15731 | 0 |
| crates/zc-services/src/project_catalog/index.rs | 3 | 15906 | 0 |
| crates/zc-services/src/project_catalog/selection_id.rs | 2 | 15731 | 0 |
| crates/zc-services/src/project_storage/contract.rs | 6 | 16564 | 0 |
| crates/zc-services/src/project_storage/index.rs | 1 | 14450 | 0 |
| crates/zc-services/src/project_workspace_navigation/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer.rs | 3 | 3804 | 0 |
| crates/zc-services/src/prompt_attachment_transfer/prompt_attachment_transfer_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/providers/api/api_endpoints.rs | 1 | 5136 | 0 |
| crates/zc-services/src/providers/api/api_json.rs | 2 | 5350 | 0 |
| crates/zc-services/src/providers/api/network_error_classifier.rs | 1 | 1903 | 0 |
| crates/zc-services/src/providers/api/node_api_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/providers/api/node_api_network.rs | 1 | 3261 | 0 |
| crates/zc-services/src/providers/api/request_id_headers.rs | 3 | 17132 | 0 |
| crates/zc-services/src/providers/source_headers.rs | 1 | 14450 | 0 |
| crates/zc-services/src/remote_projects/connection_membership.rs | 1 | 3261 | 0 |
| crates/zc-services/src/remote_projects/contract.rs | 7 | 19608 | 0 |
| crates/zc-services/src/remote_projects/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/remote_projects/workspace_settings/workspace_settings.rs | 1 | 3261 | 0 |
| crates/zc-services/src/remote_sync/remote_sync_write_access.rs | 3 | 3362 | 0 |
| crates/zc-services/src/runtime_tools/agent_proxy_env.rs | 2 | 25258 | 0 |
| crates/zc-services/src/runtime_tools/app_ca_cert.rs | 1 | 3261 | 0 |
| crates/zc-services/src/runtime_tools/client_platform.rs | 2 | 5164 | 0 |
| crates/zc-services/src/runtime_tools/provider_runtime_resolver.rs | 1 | 21997 | 0 |
| crates/zc-services/src/runtime_tools/runtime_command_env.rs | 1 | 3261 | 0 |
| crates/zc-services/src/runtime_tools/runtime_login_shell_env_capture.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/automation_cron.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/automation_cron_validation.rs | 2 | 3677 | 0 |
| crates/zc-services/src/session/automation_repo.rs | 3 | 26621 | 0 |
| crates/zc-services/src/session/automation_service.rs | 2 | 25258 | 0 |
| crates/zc-services/src/session/claude_native/claude_native_session_import_repo.rs | 1 | 21997 | 0 |
| crates/zc-services/src/session/claude_native/claude_native_session_import_service.rs | 1 | 21997 | 0 |
| crates/zc-services/src/session/claude_native/imported_claude_history_repair.rs | 2 | 22864 | 0 |
| crates/zc-services/src/session/controller_remote_identity_migration.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/legacy_task_session_file.rs | 1 | 21997 | 0 |
| crates/zc-services/src/session/mcp_workspace_scope.rs | 1 | 867 | 0 |
| crates/zc-services/src/session/off_peak_mock_gateway.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/off_peak_runtime_model.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/off_peak_server_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/off_peak_task.rs | 4 | 25801 | 0 |
| crates/zc-services/src/session/off_peak_task_repo.rs | 2 | 4624 | 0 |
| crates/zc-services/src/session/off_peak_task_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/session/session_mailbox.rs | 2 | 25258 | 0 |
| crates/zc-services/src/session/session_mode_options.rs | 1 | 15315 | 0 |
| crates/zc-services/src/session/session_realtime_port.rs | 1 | 416 | 0 |
| crates/zc-services/src/session/session_title.rs | 1 | 15315 | 0 |
| crates/zc-services/src/session/source_server_workspace_alias_repo.rs | 2 | 3610 | 0 |
| crates/zc-services/src/session/task_change_summary.rs | 2 | 18576 | 0 |
| crates/zc-services/src/session/task_index_repo.rs | 3 | 26621 | 0 |
| crates/zc-services/src/session/tasks_database/migrations.rs | 1 | 1363 | 0 |
| crates/zc-services/src/session/tasks_database/prepared.rs | 1 | 1363 | 0 |
| crates/zc-services/src/session/zcode_task_list_types.rs | 3 | 22497 | 0 |
| crates/zc-services/src/session/zcode_task_service.rs | 7 | 41426 | 0 |
| crates/zc-services/src/setting/legacy_account_connection_settings.rs | 1 | 5136 | 0 |
| crates/zc-services/src/setting/observable_setting_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/setting/setting.rs | 8 | 50064 | 0 |
| crates/zc-services/src/setting/setting_service.rs | 2 | 4624 | 0 |
| crates/zc-services/src/settings_sync/settings_sync.rs | 3 | 3804 | 0 |
| crates/zc-services/src/settings_sync/settings_sync_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/skill_sync/skill_sync.rs | 3 | 3804 | 0 |
| crates/zc-services/src/skill_sync/skill_sync_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/skills/skill_discovery_walk.rs | 2 | 3413 | 0 |
| crates/zc-services/src/skills/skills.rs | 3 | 3804 | 0 |
| crates/zc-services/src/skills/skills_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/source_server_management/source_server_management.rs | 2 | 543 | 0 |
| crates/zc-services/src/source_server_workspace/source_server_workspace.rs | 3 | 3804 | 0 |
| crates/zc-services/src/source_server_workspace/source_server_workspace_identity_channel_server.rs | 1 | 3261 | 0 |
| crates/zc-services/src/source_server_workspace/source_server_workspace_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/startup_storage/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/adapters/fs_cleaner.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/adapters/in_process_scan_runner.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/adapters/roots_resolver.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/adapters/volume_probe.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/app/ports.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/app/storage_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/storage/contract.rs | 2 | 3677 | 0 |
| crates/zc-services/src/subagents/subagents.rs | 3 | 3804 | 0 |
| crates/zc-services/src/subagents/subagents_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/system/ssh_config_alias.rs | 1 | 3261 | 0 |
| crates/zc-services/src/system/system.rs | 3 | 3804 | 0 |
| crates/zc-services/src/system/system_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/task_facts/contract.rs | 1 | 21997 | 0 |
| crates/zc-services/src/task_facts/index.rs | 1 | 21997 | 0 |
| crates/zc-services/src/task_facts/repair_subagent_task_index.rs | 1 | 21997 | 0 |
| crates/zc-services/src/task_groups/contract.rs | 3 | 3804 | 0 |
| crates/zc-services/src/task_groups/index.rs | 1 | 3261 | 0 |
| crates/zc-services/src/task_groups/migration_v6.rs | 1 | 14450 | 0 |
| crates/zc-services/src/task_groups/repository.rs | 2 | 17711 | 0 |
| crates/zc-services/src/terminal/terminal.rs | 3 | 3804 | 0 |
| crates/zc-services/src/terminal/terminal_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/window_controller/window_controller.rs | 2 | 543 | 0 |
| crates/zc-services/src/zcode_agent/cua_operation_turn_tracker.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/local_runtime_network_capture.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/topic_resource_peers.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/topic_resource_relay_channel.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/topic_resource_relay_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent.rs | 8 | 20748 | 28 |
| crates/zc-services/src/zcode_agent/zcode_agent_connection_scope.rs | 1 | 416 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_errors.rs | 1 | 416 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_plugin_params.rs | 2 | 924 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_presentation_surface.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_process_manager.rs | 2 | 4624 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_service.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_spawn_cwd.rs | 1 | 1363 | 0 |
| crates/zc-services/src/zcode_agent/zcode_agent_workflow_params.rs | 1 | 416 | 0 |
| crates/zc-services/src/zcode_agent/zcode_config_options.rs | 1 | 867 | 0 |
| crates/zc-services/src/zcode_agent/zcode_protocol_client.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_protocol_transport.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_stdio_tap_dev_config.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_stdio_transport.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_agent/zcode_task_index_syncer.rs | 2 | 4128 | 0 |
| crates/zc-services/src/zcode_agent/zcode_task_service_adapter.rs | 1 | 3261 | 0 |
| crates/zc-services/src/zcode_session/zcode_session.rs | 3 | 3804 | 0 |
| crates/zc-services/src/zcode_session/zcode_session_service.rs | 1 | 3261 | 0 |

## Files with NO ledger row that directories lean on (not counted as missing above)

| file | directories | which |
|---|---|---|
| packages/rpc/src/channels.shared.ts | 4 | (root)/collection.ts, source-server-workspace, zcode-agent, (root)/node.ts |
| packages/rpc/src/foundation.ts | 17 | (root)/memoryDiagnostics.ts, storage, broadcast, prompt-attachment-transfer, source-server-management, conversation-telemetry, gen-ui, fileWatcher, source-server-workspace, plugins, window-controller, terminal, feedback, model-provider, session, bots, zcode-agent |
| packages/rpc/src/network-telemetry-middleware.ts | 1 | zcode-agent |
| packages/rpc/src/proxy-channel.ts | 1 | (root)/collection.ts |
| packages/services/src/bigmodel/codingPlanEntitlement.ts | 1 | model-provider |
| packages/services/src/bigmodel/teamPlanApiKey.ts | 1 | model-provider |
| packages/services/src/bots/feishuChannelRuntime.ts | 1 | bots |
| packages/services/src/bots/providers/feishuAppRegistration.ts | 1 | bots |
| packages/services/src/bots/providers/feishuProvider.ts | 1 | bots |
| packages/services/src/bots/providers/weixinProvider.ts | 1 | bots |
| packages/services/src/bots/providers/weixinRegistration.ts | 1 | bots |
| packages/services/src/bots/weixinChannelRuntime.ts | 1 | bots |
| packages/services/src/coding-plan-subscription/bigmodelCodingPlanSubscriptionProvider.ts | 1 | model-provider |
| packages/services/src/coding-plan-subscription/codingPlanSubscription.ts | 4 | zcode-agent, (root)/accessor.ts, (root)/index.ts, (root)/node.ts |
| packages/services/src/coding-plan-subscription/codingPlanSubscriptionService.ts | 1 | (root)/node.ts |
| packages/services/src/conversation-share/conversationShare.ts | 3 | (root)/accessor.ts, (root)/index.ts, (root)/node.ts |
| packages/services/src/conversation-share/conversationShareArtifactSource.ts | 1 | (root)/node.ts |
| packages/services/src/conversation-share/conversationShareConnectionScope.ts | 1 | (root)/node.ts |
| packages/services/src/conversation-share/conversationShareHttpClient.ts | 1 | (root)/node.ts |
| packages/services/src/conversation-share/conversationShareService.ts | 1 | (root)/node.ts |
| packages/services/src/credential/credential.ts | 7 | orcarouter, feedback, model-provider, bots, (root)/accessor.ts, (root)/index.ts, (root)/node.ts |
| packages/services/src/credential/credentialService.ts | 2 | model-provider, (root)/node.ts |
| packages/services/src/credential/providers/credentialCipherProvider.ts | 1 | model-provider |
| packages/services/src/model-provider/bigmodelStartPlanZcodeJwt.ts | 1 | model-provider |
| packages/services/src/model-provider/zaiStartPlanBilling.ts | 1 | model-provider |
| packages/services/src/oauth/oauth.ts | 4 | feedback, (root)/accessor.ts, (root)/index.ts, (root)/node.ts |
| packages/services/src/oauth/oauthProviderLogout.ts | 1 | (root)/node.ts |
| packages/services/src/oauth/oauthService.ts | 1 | (root)/node.ts |
| packages/services/src/oauth/oauthUnauthorizedRequest.ts | 1 | (root)/node.ts |
| packages/services/src/oauth/repo/oauthCredentialRepo.ts | 1 | (root)/node.ts |
| packages/services/src/official-mcp/officialMcpCredentials.ts | 1 | (root)/node.ts |
| packages/services/src/official-mcp/officialMcpIssuanceAudit.ts | 1 | zcode-agent |
| packages/services/src/usage-stats/providers/providerBalanceTargetResolver.ts | 1 | (root)/node.ts |
| packages/services/src/usage-stats/usageStats.ts | 3 | (root)/accessor.ts, (root)/index.ts, (root)/node.ts |
| packages/services/src/usage-stats/usageStatsService.ts | 1 | (root)/node.ts |
| packages/services/src/window-project-directory/contract.ts | 2 | (root)/accessor.ts, (root)/index.ts |
| packages/services/src/window-project-directory/index.ts | 1 | (root)/index.ts |
| packages/shared/src/workspaceFileEntriesCodec.ts | 1 | file |
| packages/shared/src/workspaceFileSearch.ts | 1 | file |
| packages/zcode-cua/broker-helper-constants.js | 2 | cua-permission-broker, (root)/node.ts |
| packages/zcode-cua/broker-helper-health.js | 1 | (root)/node.ts |
| packages/zcode-cua/broker-ports.js | 3 | cua-permission-broker, (root)/index.ts, (root)/node.ts |
| packages/zcode-cua/broker-server.js | 2 | cua-permission-broker, (root)/node.ts |
| packages/zcode-cua/broker.js | 2 | cua-permission-broker, (root)/node.ts |
| packages/zcode-cua/pip-session-node.js | 1 | cua-permission-broker |
| packages/zcode-cua/pip-session.js | 2 | cua-permission-broker, zcode-agent |

Of the lines that can be ported today, 1177 (in 2 directories) lean on a file with no ledger row.

## What each module with no replacement blocks

| module | directories | their lines | of them blocked by this module alone (no skeleton, no other module) |
|---|---|---|---|
| chokidar | 1 | 2023 | 0 |
| node-forge | 1 | 1213 | 1213 |
| node:module | 2 | 14466 | 16 |
| node:readline | 2 | 36447 | 0 |
| node:stream | 1 | 940 | 0 |
| node:stream/promises | 1 | 1903 | 0 |
| node:util | 5 | 10957 | 71 |
| node:zlib | 2 | 2489 | 0 |
| vitest | 1 | 1363 | 0 |

## Rules of the tool

- Missing: a file outside the directory that is imported and whose Rust file is a one-line skeleton or absent (type imports count); an outside module with a value import and the verdict NONE FOUND (lanes/t24/replacements.tsv, evidence by names). PARTLY does not block. A file in no ledger row does not block; the sheets name each.
- Test cases: it( and test( at the start of a statement, in *.test.ts and *.spec.ts files anywhere in the original that import a file by name (through re-exporting files).
- World counts: calls of names imported from the modules of each kind, plus the globals fetch, timers, process and Date. Calls through an injected object are not counted.
- Files of these directories in no ledger row: 63 (packages/services/src/bigmodel/codingPlanEntitlement.ts, packages/services/src/bigmodel/teamPlanApiKey.ts, packages/services/src/bots/feishuChannelRuntime.ts, packages/services/src/bots/providers/feishuAppRegistration.ts, packages/services/src/bots/providers/feishuGroupMessages.ts, packages/services/src/bots/providers/feishuProvider.ts, packages/services/src/bots/providers/weixinProvider.ts, packages/services/src/bots/providers/weixinRegistration.ts, packages/services/src/bots/weixinChannelRuntime.ts, packages/services/src/coding-plan-subscription/bigmodelCodingPlanSubscriptionProvider.ts, packages/services/src/coding-plan-subscription/codingPlanSubscription.ts, packages/services/src/coding-plan-subscription/codingPlanSubscriptionService.ts, packages/services/src/coding-plan-subscription/zaiCodingPlanSubscriptionProvider.ts, packages/services/src/conversation-share/conversationShare.ts, packages/services/src/conversation-share/conversationShareArtifactDiscovery.ts, packages/services/src/conversation-share/conversationShareArtifactSource.ts, packages/services/src/conversation-share/conversationShareConnectionScope.ts, packages/services/src/conversation-share/conversationShareHttpClient.ts, packages/services/src/conversation-share/conversationShareInlineImages.ts, packages/services/src/conversation-share/conversationShareIntegrity.ts, packages/services/src/conversation-share/conversationSharePublicProjection.ts, packages/services/src/conversation-share/conversationShareService.ts, packages/services/src/conversation-share/conversationShareWorkflowSnapshot.ts, packages/services/src/conversation-share/sharedContextFormatter.ts, packages/services/src/credential/credential.ts, packages/services/src/credential/credentialService.ts, packages/services/src/credential/providers/credentialCipherProvider.ts, packages/services/src/model-provider/bigmodelStartPlanZcodeJwt.ts, packages/services/src/model-provider/zaiStartPlanBilling.ts, packages/services/src/oauth/callbackAttribution.ts, and 33 more).
