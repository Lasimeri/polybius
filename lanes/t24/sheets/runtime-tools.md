# Port sheet: runtime-tools (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 8, lines: 1213 (service-order.tsv gives the node 1213 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 0 skeleton files; 1 outside modules with no replacement (node-forge).
- Lines of files that wait on neither (through this directory's own files too): 1130.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/runtime-tools/nodeEnv.ts (file layer 0)
2. packages/services/src/runtime-tools/agentProxyEnv.ts (file layer 0)
3. packages/services/src/runtime-tools/clientPlatform.ts (file layer 0)
4. packages/services/src/runtime-tools/runtimeToolResolver.ts (file layer 0)
5. packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts (file layer 1)
6. packages/services/src/runtime-tools/appCaCert.ts (file layer 1)
7. packages/services/src/runtime-tools/runtimeCommandEnv.ts (file layer 2)
8. packages/services/src/runtime-tools/providerRuntimeResolver.ts (file layer 3)

## packages/services/src/runtime-tools/agentProxyEnv.ts

(a) 141 lines; ledger id 1875; Rust file crates/zc-services/src/runtime_tools/agent_proxy_env.rs (skeleton)

(b) exports (kind name line):
- function buildAgentProxyEnv 28
- function buildAgentCaCertEnv 40
- function buildAgentNoProxyEnv 53
- function buildAgentRuntimeEnv 69
- function buildAgentEndpointOriginEnv 103
- function buildAgentWorkspaceIdentityEnv 116

(c) leans on:
- packages/shared/src/official-mcp-auth.ts -> crates/zc-shared/src/official_mcp_auth.rs [ported]: ZCODE_WORKSPACE_IDENTITY_ENV
- packages/shared/src/runtimeEnv.ts -> crates/zc-shared/src/runtime_env.rs [ported]: ZCODE_AGENT_CA_CERT_ENV_KEY, ZCODE_HTTP_PROXY_ENV_KEY, ZCODE_NO_PROXY_ENV_KEY

(d) tests that import it (path, lines, cases):
- packages/services/test/agentProxyEnv.test.ts, 262, 19

(e) what it does to the world (calls):
- none counted

## packages/services/src/runtime-tools/appCaCert.ts

(a) 83 lines; ledger id 1876; Rust file crates/zc-services/src/runtime_tools/app_ca_cert.rs (skeleton)

(b) exports (kind name line):
- interface AppCaCertPaths 20
- function getAppCaCertPaths 25
- function ensureAppCaCert 37

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomBytes
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync, mkdirSync, writeFileSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join
- outside node-forge [NONE FOUND]: .md, .pki, default

(d) tests that import it (path, lines, cases):
- packages/services/test/appCaCert.test.ts, 41, 2

(e) what it does to the world (calls):
- file system 5: existsSync 2, mkdirSync 1, writeFileSync 2
- clock 1: new Date() 1

## packages/services/src/runtime-tools/clientPlatform.ts

(a) 33 lines; ledger id 1877; Rust file crates/zc-services/src/runtime_tools/client_platform.rs (skeleton)

(b) exports (kind name line):
- function resolveReleaseTarget 17
- function resolveReleaseArch 22
- function resolveClientConfigPlatform 27

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 5: process.arch 2, process.env 1, process.platform 2

## packages/services/src/runtime-tools/nodeEnv.ts

(a) 19 lines; ledger id 2; Rust file crates/zc-services/src/runtime_tools/node_env.rs (ported)

(b) exports (kind name line):
- type EffectiveNodeEnv 3
- function resolveEffectiveNodeEnv 5
- function isEffectiveDevelopmentNodeEnv 15

(c) leans on:
- packages/shared/src/runtimeEnv.ts -> crates/zc-shared/src/runtime_env.rs [ported]: resolveZCodeRuntimeEnv

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 2: process.env 2

## packages/services/src/runtime-tools/runtimeToolResolver.ts

(a) 167 lines; ledger id 1881; Rust file crates/zc-services/src/runtime_tools/runtime_tool_resolver.rs (skeleton)

(b) exports (kind name line):
- function prependPathEntries 72
- function appendPathEntries 80
- function findRuntimeToolBinary 103
- function buildRuntimeToolEnvPatch 144

(c) leans on:
- packages/shared/src/runtime-tool-runtime.ts -> crates/zc-shared/src/runtime_tool_runtime.rs [ported]: getRuntimeToolRuntime, type RuntimeToolId
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: accessSync, constants, existsSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: delimiter, dirname, join, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/runtimeToolResolver.test.ts, 136, 5

(e) what it does to the world (calls):
- file system 3: accessSync 1, existsSync 2
- environment 11: process.arch 1, process.cwd 3, process.env 3, process.platform 4

## packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts

(a) 246 lines; ledger id 1880; Rust file crates/zc-services/src/runtime_tools/runtime_login_shell_env_capture.rs (skeleton)

(b) exports (kind name line):
- type LoginShellExecutor 24
- function buildShellBootstrapPath 49
- function captureLoginShellEnvSnapshot 173
- function captureLoginShellEnvSnapshotSync 220

(c) leans on:
- packages/services/src/runtime-tools/runtimeToolResolver.ts -> crates/zc-services/src/runtime_tools/runtime_tool_resolver.rs [skeleton]: prependPathEntries
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: ChildProcess, execFileSync, spawn
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: accessSync, constants

(d) tests that import it (path, lines, cases):
- packages/services/test/runtimeCommandEnv.test.ts, 283, 9

(e) what it does to the world (calls):
- file system 1: accessSync 1
- child processes 3: execFileSync 1, process.kill 1, spawn 1
- timers 1: setTimeout 1
- environment 7: process.env 2, process.platform 5

## packages/services/src/runtime-tools/runtimeCommandEnv.ts

(a) 267 lines; ledger id 1879; Rust file crates/zc-services/src/runtime_tools/runtime_command_env.rs (skeleton)

(b) exports (kind name line):
- function buildLoginShellEnvPatch 112
- function normalizeRuntimeProcessEnv 128
- function buildRuntimeProcessEnvPatch 155
- function prepareRuntimeProcessEnvPatch 213
- function initializeRuntimeProcessEnv 240
- function captureLoginShellEnvSnapshot 10; passed on from packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts
- type LoginShellExecutor 10; passed on from packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts

(c) leans on:
- packages/services/src/runtime-tools/runtimeLoginShellEnvCapture.ts -> crates/zc-services/src/runtime_tools/runtime_login_shell_env_capture.rs [skeleton]: buildShellBootstrapPath, captureLoginShellEnvSnapshot, captureLoginShellEnvSnapshotSync, type LoginShellExecutor
- packages/services/src/runtime-tools/runtimeToolResolver.ts -> crates/zc-services/src/runtime_tools/runtime_tool_resolver.rs [skeleton]: appendPathEntries, buildRuntimeToolEnvPatch
- packages/shared/src/runtimeEnv.ts -> crates/zc-shared/src/runtime_env.rs [ported]: buildZCodeToolEnvPassthroughEnv, sanitizeZCodeRuntimeEnvInPlace
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: delimiter

(d) tests that import it (path, lines, cases):
- packages/services/test/runtimeCommandEnv.test.ts, 283, 9

(e) what it does to the world (calls):
- file system 1: existsSync 1
- environment 12: process.env 8, process.platform 4

## packages/services/src/runtime-tools/providerRuntimeResolver.ts

(a) 257 lines; ledger id 1878; Rust file crates/zc-services/src/runtime_tools/provider_runtime_resolver.rs (skeleton)

(b) exports (kind name line):
- function resolveProviderConfigDir 11
- function buildCleanEnv 20
- function findZCodeAgentRuntimeBinary 115
- function findZCodeAgentRuntimeNodeBundle 148
- function findBinary 171

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getDataBaseDir, getProviderWorkspaceConfigDir
- packages/services/src/runtime-tools/runtimeCommandEnv.ts -> crates/zc-services/src/runtime_tools/runtime_command_env.rs [skeleton]: buildRuntimeProcessEnvPatch
- packages/shared/src/runtimeEnv.ts -> crates/zc-shared/src/runtime_env.rs [ported]: sanitizeZCodeRuntimeEnvInPlace
- packages/shared/src/zcode-agent-runtime.ts -> crates/zc-shared/src/zcode_agent_runtime.rs [ported]: ZCODE_AGENT_RUNTIME
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: existsSync
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: homedir
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, resolve

(d) tests that import it (path, lines, cases):
- packages/services/test/providerRuntimeResolver.test.ts, 215, 10

(e) what it does to the world (calls):
- file system 4: existsSync 4
- environment 20: homedir 2, process.arch 1, process.cwd 8, process.env 4, process.platform 5
