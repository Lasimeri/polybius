# Port sheet: hooks (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 5, lines: 679 (service-order.tsv gives the node 679 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 289.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/hooks/workspaceHookSettingsModel.ts (file layer 0)
2. packages/services/src/hooks/workspaceHookConfigMutation.ts (file layer 0)
3. packages/services/src/hooks/hooks.ts (file layer 1)
4. packages/services/src/hooks/hooksService.ts (file layer 2)
5. packages/services/src/hooks/index.ts (file layer 3)

## packages/services/src/hooks/hooks.ts

(a) 45 lines; ledger id 1942; Rust file crates/zc-services/src/hooks/hooks.rs (skeleton)

(b) exports (kind name line):
- interface IHooksService 6
- constant IHooksService 45

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/hooks.ts -> crates/zc-shared/src/hooks.rs [ported]: type Hook
- packages/shared/src/workspace-hook-digest.ts -> crates/zc-shared/src/workspace_hook_digest.rs [ported]: type WorkspaceHookBundleSnapshotData
- packages/shared/src/zcode-protocol/index.ts -> crates/zc-shared/src/zcode_protocol/index.rs [ported]: type ZCodeWorkspaceHookTrustGrantResult

(d) tests that import it (path, lines, cases):
- packages/desktop/test/remoteWorkspaceSessionServices.test.ts, 206, 5

(e) what it does to the world (calls):
- none counted

## packages/services/src/hooks/workspaceHookConfigMutation.ts

(a) 6 lines; ledger id 1945; Rust file crates/zc-services/src/hooks/workspace_hook_config_mutation.rs (skeleton)

(b) exports (kind name line):
- function atomicWriteWorkspaceHookConfig 1; passed on from packages/shared/src/workspace-hook-mutation.ts
- function writeWorkspaceHookConfiguredToggle 1; passed on from packages/shared/src/workspace-hook-mutation.ts
- class WorkspaceHookMutationError 1; passed on from packages/shared/src/workspace-hook-mutation.ts
- interface AtomicWorkspaceHookConfigWriteOptions 1; passed on from packages/shared/src/workspace-hook-mutation.ts

(c) leans on:
- packages/shared/src/workspace-hook-mutation.ts -> crates/zc-shared/src/workspace_hook_mutation.rs [ported]: WorkspaceHookMutationError, atomicWriteWorkspaceHookConfig, type AtomicWorkspaceHookConfigWriteOptions, writeWorkspaceHookConfiguredToggle

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/hooks/workspaceHookSettingsModel.ts

(a) 283 lines; ledger id 1946; Rust file crates/zc-services/src/hooks/workspace_hook_settings_model.rs (skeleton)

(b) exports (kind name line):
- interface LegacyHookDefinition 19
- interface LegacyHooksConfig 37
- function fromProjectSnapshot 161
- function fromUserZCodeSource 195
- function fromLegacyHooksConfig 216
- function toZCodeHooksEvents 251
- function resolveNextRootEnabled 269

(c) leans on:
- packages/shared/src/hooks.ts -> crates/zc-shared/src/hooks.rs [ported]: type Hook, type HookConfiguredState, type HookEvent, type WorkspaceHookDiscoveryState
- packages/shared/src/settings-source.ts -> crates/zc-shared/src/settings_source.rs [ported]: type SettingsDirectoryLocation
- packages/shared/src/workspace-hook-config.ts -> crates/zc-shared/src/workspace_hook_config.rs [ported]: type WorkspaceHookDefinition, type WorkspaceHookRuntimeRoot, type WorkspaceHookSourceInput, type WorkspaceHooksConfig
- packages/shared/src/workspace-hook-digest.ts -> crates/zc-shared/src/workspace_hook_digest.rs [ported]: resolveWorkspaceHookEntries, type CanonicalWorkspaceHookEntryData, type WorkspaceHookBundleSnapshotData
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/hooks/hooksService.ts

(a) 343 lines; ledger id 1943; Rust file crates/zc-services/src/hooks/hooks_service.rs (skeleton)

(b) exports (kind name line):
- function createHooksService 329

(c) leans on:
- packages/services/src/hooks/hooks.ts -> crates/zc-services/src/hooks/hooks.rs [skeleton]: type IHooksService
- packages/services/src/hooks/workspaceHookSettingsModel.ts -> crates/zc-services/src/hooks/workspace_hook_settings_model.rs [skeleton]: fromLegacyHooksConfig, fromProjectSnapshot, fromUserZCodeSource, resolveNextRootEnabled, toZCodeHooksEvents, type LegacyHooksConfig
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- packages/shared/src/hooks.ts -> crates/zc-shared/src/hooks.rs [ported]: type Hook, type HookEvent
- packages/shared/src/settings-source.ts -> crates/zc-shared/src/settings_source.rs [ported]: type SettingsDirectoryLocation, type SettingsDirectorySource
- packages/shared/src/workspace-hook-config.ts -> crates/zc-shared/src/workspace_hook_config.rs [ported]: createWorkspaceHookSourceInput, readWorkspaceHookProjectSources, resolveWorkspaceHookRuntimeRoot, type WorkspaceHookSourceInput, type WorkspaceHooksConfig, workspaceHooksConfigSchema
- packages/shared/src/workspace-hook-digest.ts -> crates/zc-shared/src/workspace_hook_digest.rs [ported]: buildWorkspaceHookBundleSnapshot, type WorkspaceHookBundleSnapshotData
- packages/shared/src/workspace-hook-mutation.ts -> crates/zc-shared/src/workspace_hook_mutation.rs [ported]: atomicWriteWorkspaceHookConfig
- packages/shared/src/workspace-hook-trust-store-file.ts -> crates/zc-shared/src/workspace_hook_trust_store_file.rs [ported]: parseWorkspaceHookTrustStoreContent
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: readFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, resolve

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 3: existsSync 1, readFile 2
- environment 3: homedir 1, process.env 2

## packages/services/src/hooks/index.ts

(a) 2 lines; ledger id 1944; Rust file crates/zc-services/src/hooks/index.rs (skeleton)

(b) exports (kind name line):
- interface IHooksService 1; passed on from packages/services/src/hooks/hooks.ts
- function createHooksService 2; passed on from packages/services/src/hooks/hooksService.ts

(c) leans on:
- packages/services/src/hooks/hooks.ts -> crates/zc-services/src/hooks/hooks.rs [skeleton]: IHooksService
- packages/services/src/hooks/hooksService.ts -> crates/zc-services/src/hooks/hooks_service.rs [skeleton]: createHooksService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted
