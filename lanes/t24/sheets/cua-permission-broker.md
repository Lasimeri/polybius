# Port sheet: cua-permission-broker (file layers 0 to 4)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 11, lines: 2027 (service-order.tsv gives the node 2027 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 1 skeleton files (crates/zc-services/src/descriptors.rs); 0 outside modules with no replacement.
- Lines of files that wait on neither (through this directory's own files too): 1559.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/cua-permission-broker/windowsCuaDevRuntime.ts (file layer 0)
2. packages/services/src/cua-permission-broker/cuaStandaloneStatusLaunch.ts (file layer 0)
3. packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts (file layer 0)
4. packages/services/src/cua-permission-broker/cuaHelperInstaller.ts (file layer 0)
5. packages/services/src/cua-permission-broker/cuaPermissionService.ts (file layer 1)
6. packages/services/src/cua-permission-broker/cuaPipSession.ts (file layer 1)
7. packages/services/src/cua-permission-broker/cuaPipSessionService.ts (file layer 2)
8. packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts (file layer 2)
9. packages/services/src/cua-permission-broker/stableCuaTransport.ts (file layer 2)
10. packages/services/src/cua-permission-broker/windowsCuaDevHelperHost.ts (file layer 3)
11. packages/services/src/cua-permission-broker/index.ts (file layer 4)

## packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts

(a) 96 lines; ledger id 1899; Rust file crates/zc-services/src/cua_permission_broker/cua_agent_admission_gate.rs (skeleton)

(b) exports (kind name line):
- interface CuaAgentSpawnAdmissionContext 1
- class CuaAgentAdmissionGate 20; public methods: beginRecovery, commitRecovery, failRecovery, isRecovering, waitForSpawnAdmission

(c) leans on:
- nothing

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/cua-permission-broker/cuaHelperInstaller.ts

(a) 53 lines; ledger id 1900; Rust file crates/zc-services/src/cua_permission_broker/cua_helper_installer.rs (skeleton)

(b) exports (kind name line):
- function normalizeCuaHelperArch 14
- function normalizeCuaHelperArchs 28
- function canonicalizeCuaHelperInstallerOptions 32
- function createCanonicalCuaHelperInstaller 48

(c) leans on:
- NO LEDGER ROW: packages/zcode-cua/broker-server.js: createCuaHelperInstaller, defaultCuaHelperVerifierDependencies, type CuaHelperInstaller, type CuaHelperInstallerOptions

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/cua-permission-broker/cuaPermissionService.ts

(a) 55 lines; ledger id 1901; Rust file crates/zc-services/src/cua_permission_broker/cua_permission_service.rs (skeleton)

(b) exports (kind name line):
- interface ICuaPermissionService 51
- constant ICuaPermissionService 53
- type CuaPermissionState 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionStatus 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionStatusUnavailable 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionStatusResult 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionStatusQueryOptions 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionRestartResult 33; passed on from packages/zcode-cua/broker.js
- type CuaPermissionRestartOptions 33; passed on from packages/zcode-cua/broker.js
- function isCuaPermissionStatusAvailable 46; passed on from packages/zcode-cua/broker-ports.js
- function shouldRunCuaScreenCaptureProbe 46; passed on from packages/zcode-cua/broker-ports.js

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- NO LEDGER ROW: packages/zcode-cua/broker-ports.js: isCuaPermissionStatusAvailable, shouldRunCuaScreenCaptureProbe
- NO LEDGER ROW: packages/zcode-cua/broker.js: type CuaPermissionRestartOptions, type CuaPermissionRestartResult, type CuaPermissionState, type CuaPermissionStatus, type CuaPermissionStatusQueryOptions, type CuaPermissionStatusResult, type CuaPermissionStatusUnavailable, type ICuaPermissionService

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/cua-permission-broker/cuaPipSession.ts

(a) 17 lines; ledger id 1902; Rust file crates/zc-services/src/cua_permission_broker/cua_pip_session.rs (skeleton)

(b) exports (kind name line):
- interface CuaPipSessionService 9
- constant ICuaPipSessionService 15

(c) leans on:
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- NO LEDGER ROW: packages/zcode-cua/pip-session.js: type PipSessionEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- none counted

## packages/services/src/cua-permission-broker/cuaPipSessionService.ts

(a) 285 lines; ledger id 1903; Rust file crates/zc-services/src/cua_permission_broker/cua_pip_session_service.rs (skeleton)

(b) exports (kind name line):
- interface CuaPipPresentationCredentials 10
- function createCuaPipSessionService 44

(c) leans on:
- packages/services/src/cua-permission-broker/cuaPipSession.ts -> crates/zc-services/src/cua_permission_broker/cua_pip_session.rs [skeleton]: type CuaPipSessionService
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- NO LEDGER ROW: packages/zcode-cua/pip-session-node.js: createPipSessionClient, type PipSessionClient, type PipSessionClientOptions
- NO LEDGER ROW: packages/zcode-cua/pip-session.js: type PipSessionEvent

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 1: setTimeout 1
- clock 2: Date.now 2

## packages/services/src/cua-permission-broker/cuaStandaloneStatusLaunch.ts

(a) 43 lines; ledger id 1904; Rust file crates/zc-services/src/cua_permission_broker/cua_standalone_status_launch.rs (skeleton)

(b) exports (kind name line):
- function resolveStandaloneStatusLaunchCandidates 11
- interface StandaloneStatusLaunchAppPathOptions 26
- function resolveStandaloneStatusLaunchAppPath 33

(c) leans on:
- NO LEDGER ROW: packages/zcode-cua/broker-helper-constants.js: DEV_HELPER_APP_NAME, HELPER_APP_NAME
- NO LEDGER ROW: packages/zcode-cua/broker-server.js: isCuaLocalDevelopmentRuntime, resolveCuaHelperInstallRoot, resolveHelperAppName, standaloneHelperCandidatePaths
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 1: process.env 1

## packages/services/src/cua-permission-broker/windowsCuaDevRuntime.ts

(a) 571 lines; ledger id 1908; Rust file crates/zc-services/src/cua_permission_broker/windows_cua_dev_runtime.rs (skeleton)

(b) exports (kind name line):
- interface WindowsCuaRuntime 13
- interface WindowsCuaRuntimeFileSystem 21
- interface WindowsCuaRuntimeResolveOptions 28
- type WindowsCuaDevRuntimeResolutionReason 38
- class WindowsCuaDevRuntimeResolutionError 52; public methods: constructor
- function resolveWindowsCuaRuntime 78

(c) leans on:
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: createHash
- outside node:fs (types only) [PARTLY crates/zc-libs/src/fsx.rs]: Stats
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: * (namespace), .lstat, .readFile, .realpath, .stat
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: isAbsolute, join, relative, resolve, sep, win32

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 5: fs.lstat 1, fs.readFile 2, fs.realpath 1, fs.stat 1
- environment 6: process.arch 1, process.env 1, process.execPath 2, process.platform 1, process.versions 1

## packages/services/src/cua-permission-broker/stableCuaTransport.ts

(a) 51 lines; ledger id 1906; Rust file crates/zc-services/src/cua_permission_broker/stable_cua_transport.rs (skeleton)

(b) exports (kind name line):
- interface StableCuaWinRecipe 7
- function getStableCuaPipeName 19
- function resolveStableCuaWinRecipe 24
- function __resetStableCuaTransportForTest 47

(c) leans on:
- packages/services/src/cua-permission-broker/windowsCuaDevRuntime.ts -> crates/zc-services/src/cua_permission_broker/windows_cua_dev_runtime.rs [skeleton]: resolveWindowsCuaRuntime
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger
- NO LEDGER ROW: packages/zcode-cua/broker.js: mintBrokerSocketPath

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- environment 1: process.env 1

## packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts

(a) 239 lines; ledger id 1909; Rust file crates/zc-services/src/cua_permission_broker/windows_cua_helper_host_support.rs (skeleton)

(b) exports (kind name line):
- constant CONTROL_PROTOCOL 15
- constant ADDON_ENV 16
- interface WindowsCuaChild 18
- interface WindowsCuaChildProcessAdapter 26
- interface WindowsCuaHelperHostOptions 31
- interface Generation 44
- constant defaultChildProcess 55
- constant defaultSocketPathFactory 63
- constant defaultHealthProbe 64
- class WindowsCuaChildLifecycle 67; public methods: constructor, kill, logFailure, off, on, sendShutdown, terminate
- type WindowsDevHelperControlMessage 185
- function parseReadyMessage 202
- function isExactHealthPid 230
- function asError 237

(c) leans on:
- packages/services/src/cua-permission-broker/windowsCuaDevRuntime.ts -> crates/zc-services/src/cua_permission_broker/windows_cua_dev_runtime.rs [skeleton]: type WindowsCuaRuntime
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: type ServiceLogger
- NO LEDGER ROW: packages/zcode-cua/broker-server.js: HELPER_ADDON_ENV, WINDOWS_DEV_CONTROL_PROTOCOL
- NO LEDGER ROW: packages/zcode-cua/broker.js: mintBrokerSocketPath, probeHelperHealth, type HelperHealth
- outside node:child_process [PARTLY crates/zc-rt/src/child.rs]: ForkOptions, fork

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- child processes 1: nodeFork 1
- timers 1: setTimeout 1

## packages/services/src/cua-permission-broker/windowsCuaDevHelperHost.ts

(a) 506 lines; ledger id 1907; Rust file crates/zc-services/src/cua_permission_broker/windows_cua_dev_helper_host.rs (skeleton)

(b) exports (kind name line):
- type ManagedCuaProductHelperHost 41
- class WindowsCuaHelperHost 51; public methods: checkHealth, constructor, pluginAuthority, restart, restartAfterCurrentStart, restartAfterCurrentStartPreservingTransport, running, socketPath, start, stop, waitForTransport
- interface WindowsCuaChild 27; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts
- interface WindowsCuaChildProcessAdapter 27; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts
- interface WindowsCuaHelperHostOptions 27; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts

(c) leans on:
- packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts -> crates/zc-services/src/cua_permission_broker/windows_cua_helper_host_support.rs [skeleton]: ADDON_ENV, WindowsCuaChildLifecycle, asError, defaultChildProcess, defaultHealthProbe, defaultSocketPathFactory, isExactHealthPid, parseReadyMessage, type Generation, type WindowsCuaChild, type WindowsCuaChildProcessAdapter, type WindowsCuaHelperHostOptions
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- NO LEDGER ROW: packages/zcode-cua/broker-server.js: type CuaHelperHandle, type CuaHelperTransportRestartResult, type CuaProductHelperHost
- NO LEDGER ROW: packages/zcode-cua/broker.js: type HelperHealth
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomBytes

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- timers 2: setTimeout 2
- environment 1: process.pid 1

## packages/services/src/cua-permission-broker/index.ts

(a) 111 lines; ledger id 1905; Rust file crates/zc-services/src/cua_permission_broker/index.rs (skeleton)

(b) exports (kind name line):
- re-export * of '@zcode/zcode-cua/broker/server' 27
- class CuaAgentAdmissionGate 30; passed on from packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts
- interface CuaAgentSpawnAdmissionContext 30; passed on from packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts
- interface ICuaPermissionService 35; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- function isCuaPermissionStatusAvailable 35; passed on from packages/zcode-cua/broker-ports.js
- function shouldRunCuaScreenCaptureProbe 35; passed on from packages/zcode-cua/broker-ports.js
- type CuaPermissionState 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionStatus 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionStatusUnavailable 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionStatusResult 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionStatusQueryOptions 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionRestartResult 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- type CuaPermissionRestartOptions 40; passed on from packages/services/src/cua-permission-broker/cuaPermissionService.ts
- class BrokerError 53; passed on from packages/zcode-cua/broker.js
- constant actionUnavailable 53; passed on from packages/zcode-cua/broker.js
- function dispatchRequest 53; passed on from packages/zcode-cua/broker.js
- function errorResponse 53; passed on from packages/zcode-cua/broker.js
- function errorResponseFromException 53; passed on from packages/zcode-cua/broker.js
- function handleRequestLine 53; passed on from packages/zcode-cua/broker.js
- constant elementUnavailable 53; passed on from packages/zcode-cua/broker.js
- constant foregroundRequired 53; passed on from packages/zcode-cua/broker.js
- function isBrokerMethod 53; passed on from packages/zcode-cua/broker.js
- function isReadOnlyBrokerMethod 53; passed on from packages/zcode-cua/broker.js
- function okResponse 53; passed on from packages/zcode-cua/broker.js
- constant notAuthorized 53; passed on from packages/zcode-cua/broker.js
- constant notSelectable 53; passed on from packages/zcode-cua/broker.js
- constant notSettable 53; passed on from packages/zcode-cua/broker.js
- function parseRequestLine 53; passed on from packages/zcode-cua/broker.js
- function serializeResponse 53; passed on from packages/zcode-cua/broker.js
- function callBrokerMethod 53; passed on from packages/zcode-cua/broker.js
- constant BROKER_SOCKET_ENV 53; passed on from packages/zcode-cua/broker.js
- constant BROKER_UNAVAILABLE_ENV 53; passed on from packages/zcode-cua/broker.js
- function mintBrokerSocketPath 53; passed on from packages/zcode-cua/broker.js
- function resolveBrokerSocketPath 53; passed on from packages/zcode-cua/broker.js
- class CuaHelperError 53; passed on from packages/zcode-cua/broker.js
- function isCuaHelperError 53; passed on from packages/zcode-cua/broker.js
- type BrokerErrorCode 86; passed on from packages/zcode-cua/broker.js
- type BrokerMethod 86; passed on from packages/zcode-cua/broker.js
- type BrokerRequest 86; passed on from packages/zcode-cua/broker.js
- type BrokerResponse 86; passed on from packages/zcode-cua/broker.js
- type CuaHelperErrorCode 86; passed on from packages/zcode-cua/broker.js
- type NativeAutomationBackend 86; passed on from packages/zcode-cua/broker.js
- class WindowsCuaHelperHost 95; passed on from packages/services/src/cua-permission-broker/windowsCuaDevHelperHost.ts
- type ManagedCuaProductHelperHost 96; passed on from packages/services/src/cua-permission-broker/windowsCuaDevHelperHost.ts
- interface WindowsCuaChild 96; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts
- interface WindowsCuaChildProcessAdapter 96; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts
- interface WindowsCuaHelperHostOptions 96; passed on from packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts
- function resolveStandaloneStatusLaunchAppPath 103; passed on from packages/services/src/cua-permission-broker/cuaStandaloneStatusLaunch.ts
- function resolveStandaloneStatusLaunchCandidates 103; passed on from packages/services/src/cua-permission-broker/cuaStandaloneStatusLaunch.ts
- function createCuaPipSessionService 108; passed on from packages/services/src/cua-permission-broker/cuaPipSessionService.ts
- constant ICuaPipSessionService 109; passed on from packages/services/src/cua-permission-broker/cuaPipSession.ts
- interface CuaPipPresentationCredentials 110; passed on from packages/services/src/cua-permission-broker/cuaPipSessionService.ts
- interface CuaPipSessionService 111; passed on from packages/services/src/cua-permission-broker/cuaPipSession.ts

(c) leans on:
- packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts -> crates/zc-services/src/cua_permission_broker/cua_agent_admission_gate.rs [skeleton]: CuaAgentAdmissionGate, type CuaAgentSpawnAdmissionContext
- packages/services/src/cua-permission-broker/cuaPermissionService.ts -> crates/zc-services/src/cua_permission_broker/cua_permission_service.rs [skeleton]: ICuaPermissionService, type CuaPermissionRestartOptions, type CuaPermissionRestartResult, type CuaPermissionState, type CuaPermissionStatus, type CuaPermissionStatusQueryOptions, type CuaPermissionStatusResult, type CuaPermissionStatusUnavailable
- packages/services/src/cua-permission-broker/cuaPipSession.ts -> crates/zc-services/src/cua_permission_broker/cua_pip_session.rs [skeleton]: ICuaPipSessionService, type CuaPipSessionService
- packages/services/src/cua-permission-broker/cuaPipSessionService.ts -> crates/zc-services/src/cua_permission_broker/cua_pip_session_service.rs [skeleton]: createCuaPipSessionService, type CuaPipPresentationCredentials
- packages/services/src/cua-permission-broker/cuaStandaloneStatusLaunch.ts -> crates/zc-services/src/cua_permission_broker/cua_standalone_status_launch.rs [skeleton]: resolveStandaloneStatusLaunchAppPath, resolveStandaloneStatusLaunchCandidates
- packages/services/src/cua-permission-broker/windowsCuaDevHelperHost.ts -> crates/zc-services/src/cua_permission_broker/windows_cua_dev_helper_host.rs [skeleton]: WindowsCuaHelperHost, type ManagedCuaProductHelperHost
- packages/services/src/cua-permission-broker/windowsCuaHelperHostSupport.ts -> crates/zc-services/src/cua_permission_broker/windows_cua_helper_host_support.rs [skeleton]: type WindowsCuaChild, type WindowsCuaChildProcessAdapter, type WindowsCuaHelperHostOptions
- NO LEDGER ROW: packages/zcode-cua/broker-ports.js: isCuaPermissionStatusAvailable, shouldRunCuaScreenCaptureProbe
- NO LEDGER ROW: packages/zcode-cua/broker-server.js: (re-exports all)
- NO LEDGER ROW: packages/zcode-cua/broker.js: BROKER_SOCKET_ENV, BROKER_UNAVAILABLE_ENV, BrokerError, CuaHelperError, actionUnavailable, callBrokerMethod, dispatchRequest, elementUnavailable, errorResponse, errorResponseFromException, foregroundRequired, handleRequestLine, isBrokerMethod, isCuaHelperError, isReadOnlyBrokerMethod, mintBrokerSocketPath, notAuthorized, notSelectable, notSettable, okResponse, parseRequestLine, resolveBrokerSocketPath, serializeResponse, type BrokerErrorCode, type BrokerMethod, type BrokerRequest, type BrokerResponse, type CuaHelperErrorCode, type NativeAutomationBackend

(d) tests that import it (path, lines, cases):
- packages/services/test/zcodeLegacyTaskCompatTaskIndex.test.ts, 5400, 97

(e) what it does to the world (calls):
- none counted
