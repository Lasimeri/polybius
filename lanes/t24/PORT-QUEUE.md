# The port queue of the services

Made at commit 12d1c39 (two porting lanes at work in crates/). The queue: lanes/t24/PORT-QUEUE.tsv. Tools, in order: lanes/t24/tools/prep10.c, sheets5.c, queue10.c (commands in lanes/t24/STATUS.md).
The tables lanes/t25/service-files.tsv and service-file-edges.tsv were made before the three credential files had a row: prep10.c adds them in a copy (lanes/t24/rerun-r10/). Module verdicts (wait kind 4) are still those of run 4, judged by names.

## Against the queue of run 9

| measure | run 9 | now |
|---|---|---|
| skeletons | 416 | 414 |
| their lines | 104204 | 103976 |
| READY files | 103 | 135 |
| READY lines | 9496 | 10826 |

- Rows that left the queue (ported): 5, 533 lines, of them READY in run 9: 5.
- Rows that are new: 3, 305 lines, of them READY: 1.
- Old rows that became READY: 36, 1844 lines. Old rows that lost READY: 0, 0 lines.

## The files of crates/zc-rpc, first in the queue

| pos | rust file | lines | state | service rows that wait on it directly | their lines |
|---|---|---|---|---|---|
| 1 | crates/zc-rpc/src/foundation.rs | 260 | skeleton, READY | 37 | 32770 |
| 2 | crates/zc-rpc/src/buffer.rs | 88 | skeleton, READY | 0 | 0 |
| 3 | crates/zc-rpc/src/serialization.rs | 291 | skeleton, waits | 0 | 0 |

## What crates/zc-rpc/src/foundation.rs frees

FILES THAT BECOME READY THE MOMENT IT IS PORTED: 11, 511 lines (their only wait is that file). Rows that wait on it at all: 37, 32770 lines.

| pos | file | lines |
|---|---|---|
| 6 | packages/services/src/memoryDiagnostics.ts | 26 |
| 16 | packages/services/src/storage/contract.ts | 35 |
| 34 | packages/services/src/zcode-agent/zcodeProtocolTransport.ts | 18 |
| 84 | packages/services/src/gen-ui/app/ports.ts | 15 |
| 150 | packages/services/src/gen-ui/contract.ts | 27 |
| 154 | packages/services/src/broadcast/broadcast.ts | 54 |
| 165 | packages/services/src/feedback/feedback.ts | 67 |
| 166 | packages/services/src/fileWatcher/fileWatcher.ts | 25 |
| 176 | packages/services/src/plugins/pluginManagement.ts | 121 |
| 179 | packages/services/src/prompt-attachment-transfer/promptAttachmentTransfer.ts | 48 |
| 200 | packages/services/src/source-server-management/sourceServerManagement.ts | 75 |

## The queue as sheets5.c states it (its positions are those of the .tsv less 3)

- Ledger files of crate zc-services: 426; ported: 12; rows of the queue (skeletons): 414, 103976 lines.
- Order: file layer (lanes/t25/service-files.tsv), then the number of package files that import the file (most first, lanes/t25/service-file-edges.tsv), then path.
- Waits on: (1) package files it imports that are skeletons, by the t25 edges, type imports count; (2) skeleton files of other crates and (3) files in no ledger row, by this tool's resolver (imports followed through re-exports to the file that declares the name); (4) outside modules with a VALUE import and verdict NONE FOUND or PARTLY (lanes/t24/replacements.tsv, verdicts by NAMES, run 4). PARTLY blocks here; in SHEETS.md and the sheets it does not.
- A PARTLY module blocks every importer, also one that takes only names the port already has: lanes/t24/replacement-needs.tsv says which names each takes.
- Check of (1): layer 0 files that wait on a package file: 0. The resolver finds a skeleton package file that the t25 edges do not list for 0 rows (0 of layer 0, 0 READY rows); they are in dep-diff.tsv in the work directory of the run and are NOT counted in (1).

| waits on | files | their lines |
|---|---|---|
| (1) a package skeleton | 210 | 83226 |
| (2) a skeleton of another crate | 37 | 32770 |
| (3) a file with no ledger row | 25 | 30075 |
| (4) a module NONE FOUND or PARTLY | 140 | 71234 |

Not READY, but the only waits are files banned by path (never ported: the porting lane needs a ruling on the import): 1 files, 568 lines. Not READY, but the only waits are PARTLY modules: 42 files, 6984 lines.

(A file is in every row whose kind it waits on.)

## READY today: 135 files, 10826 lines

| file layer | skeletons | their lines | READY | READY lines |
|---|---|---|---|---|
| 0 | 138 | 13848 | 94 | 7638 |
| 1 | 99 | 11529 | 36 | 1752 |
| 2 | 84 | 26215 | 4 | 1432 |
| 3 | 41 | 10666 | 0 | 0 |
| 4 | 27 | 8429 | 1 | 4 |
| 5 | 16 | 14895 | 0 | 0 |
| 6 | 6 | 8362 | 0 | 0 |
| 7 | 2 | 6771 | 0 | 0 |
| 8 | 1 | 3261 | 0 | 0 |

### The 40 largest READY files

| file | lines | layer | importers | test cases |
|---|---|---|---|---|
| packages/services/src/session/offPeakMockGateway.ts | 893 | 2 | 2 | 0 |
| packages/services/src/model-provider/legacyModelProviderSerialized.ts | 881 | 0 | 3 | 11 |
| packages/services/src/subagents/subagentMarkdown.ts | 435 | 0 | 1 | 1 |
| packages/services/src/git/gitCommitMessageGenerator.ts | 356 | 2 | 2 | 26 |
| packages/services/src/fs/fsFaultInjection.ts | 342 | 0 | 3 | 22 |
| packages/services/src/bots/messages.ts | 300 | 0 | 3 | 0 |
| packages/services/src/session/offPeakResidentExecutions.ts | 252 | 0 | 1 | 9 |
| packages/services/src/process/processTreeWaiter.ts | 248 | 1 | 1 | 0 |
| packages/services/src/session/fileChangeTracker.ts | 241 | 0 | 0 | 14 |
| packages/services/src/providers/codexConfigToml.ts | 233 | 0 | 0 | 4 |
| packages/services/src/session/continuousStreamCoalescer.ts | 226 | 0 | 0 | 9 |
| packages/services/src/storage/domain/storageCatalog.ts | 221 | 0 | 5 | 6 |
| packages/services/src/session/tasksDatabase/source-server-schema-v5.ts | 213 | 0 | 1 | 0 |
| packages/services/src/session/tasksDatabase/schema-v1.ts | 187 | 0 | 1 | 3 |
| packages/services/src/commands/commandFileParser.ts | 165 | 0 | 2 | 0 |
| packages/services/src/bots/topicResource.ts | 163 | 0 | 3 | 10 |
| packages/services/src/runtime-tools/agentProxyEnv.ts | 141 | 0 | 2 | 19 |
| packages/services/src/session/taskChangeSummary.ts | 138 | 0 | 2 | 6 |
| packages/services/src/plugin-ui-bridge/contract.ts | 135 | 1 | 10 | 3 |
| packages/services/src/session/zcodeTaskListTypes.ts | 123 | 0 | 6 | 59 |
| packages/services/src/bots/workspaceHelpers.ts | 121 | 0 | 2 | 0 |
| packages/services/src/git/repo/gitCliTypes.ts | 119 | 0 | 4 | 23 |
| packages/services/src/bots/botsDeliveryLog.ts | 118 | 0 | 3 | 0 |
| packages/services/src/bots/commandParser.ts | 117 | 0 | 1 | 4 |
| packages/services/src/bots/topicContinuation.ts | 112 | 0 | 1 | 8 |
| packages/services/src/project/autoArchiveScheduler.ts | 111 | 2 | 2 | 5 |
| packages/services/src/model-provider/remoteModelCatalog.ts | 108 | 0 | 2 | 14 |
| packages/services/src/setting/normalizeSettingsPatch.ts | 102 | 0 | 1 | 0 |
| packages/services/src/session/sessionModeOptions.ts | 99 | 0 | 1 | 0 |
| packages/services/src/session/tasksDatabase/provider-selection-v2.ts | 99 | 0 | 1 | 0 |
| packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts | 96 | 0 | 1 | 0 |
| packages/services/src/bots/config.ts | 94 | 0 | 4 | 0 |
| packages/services/src/bots/topicHistory.ts | 93 | 0 | 1 | 179 |
| packages/services/src/process/runtimeProcessLifecycle.ts | 88 | 0 | 2 | 0 |
| packages/services/src/providers/api/networkErrorClassifier.ts | 88 | 0 | 1 | 0 |
| packages/services/src/project-storage/schema.ts | 87 | 0 | 3 | 9 |
| packages/services/src/session/automationCronValidation.ts | 85 | 0 | 4 | 97 |
| packages/services/src/file/file.ts | 82 | 1 | 5 | 25 |
| packages/services/src/bots/providers/providerRequest.ts | 80 | 0 | 2 | 4 |
| packages/services/src/onboarding/onboardingRecord.ts | 78 | 1 | 4 | 7 |

## What unblocks the most lines: the ten first

Ranked by the lines of all files that wait on it DIRECTLY. ALONE: it is the only thing the file waits on, so porting or replacing it makes the file READY. Files behind those (indirect waits) are not added.

| skeleton or module | kind | files alone | lines alone | files with others | lines with others | lines together |
|---|---|---|---|---|---|---|
| node:path | module | 5 | 639 | 92 | 62068 | 62707 |
| node:crypto | module | 7 | 896 | 43 | 44239 | 45135 |
| node:fs/promises | module | 2 | 131 | 73 | 41874 | 42005 |
| packages/rpc/src/foundation.ts | other-crate skeleton | 11 | 511 | 26 | 32259 | 32770 |
| node:fs | module | 0 | 0 | 33 | 27911 | 27911 |
| node:os | module | 0 | 0 | 30 | 24558 | 24558 |
| packages/services/src/memoryDiagnostics.ts | package skeleton | 0 | 0 | 6 | 23560 | 23560 |
| packages/services/src/setting/setting.ts | package skeleton | 1 | 33 | 10 | 23475 | 23508 |
| packages/services/src/zcode-agent/zcodeAgent.ts | package skeleton | 3 | 500 | 17 | 22122 | 22622 |
| packages/services/src/session/zcodeTaskService.ts | package skeleton | 0 | 0 | 9 | 20292 | 20292 |

## Files with no ledger row that skeletons wait on (42 files)

| file | banned by path | files alone | lines alone | files with others | lines with others | lines together |
|---|---|---|---|---|---|---|
| packages/services/src/coding-plan-subscription/codingPlanSubscription.ts | no | 0 | 0 | 4 | 10568 | 10568 |
| packages/services/src/bots/feishuChannelRuntime.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/services/src/bots/providers/feishuAppRegistration.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/services/src/bots/providers/feishuProvider.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/services/src/bots/providers/weixinProvider.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/services/src/bots/providers/weixinRegistration.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/services/src/bots/weixinChannelRuntime.ts | yes | 0 | 0 | 1 | 9891 | 9891 |
| packages/zcode-cua/pip-session.js | no | 2 | 355 | 2 | 7049 | 7404 |
| packages/services/src/official-mcp/officialMcpIssuanceAudit.ts | no | 0 | 0 | 1 | 6764 | 6764 |
| packages/rpc/src/network-telemetry-middleware.ts | no | 0 | 0 | 1 | 5845 | 5845 |
| packages/zcode-cua/broker.js | no | 0 | 0 | 6 | 4223 | 4223 |
| packages/zcode-cua/broker-server.js | no | 1 | 53 | 5 | 4160 | 4213 |
| packages/services/src/oauth/oauth.ts | no | 0 | 0 | 4 | 4083 | 4083 |
| packages/zcode-cua/broker-ports.js | no | 0 | 0 | 4 | 3843 | 3843 |
| packages/rpc/src/channels.shared.ts | no | 0 | 0 | 6 | 3804 | 3804 |
| packages/services/src/conversation-share/conversationShare.ts | no | 0 | 0 | 3 | 3804 | 3804 |
| packages/services/src/usage-stats/usageStats.ts | no | 0 | 0 | 3 | 3804 | 3804 |
| packages/zcode-cua/broker-helper-constants.js | no | 0 | 0 | 2 | 3304 | 3304 |
| packages/services/src/coding-plan-subscription/codingPlanSubscriptionService.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/conversation-share/conversationShareArtifactSource.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/conversation-share/conversationShareConnectionScope.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/conversation-share/conversationShareHttpClient.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/conversation-share/conversationShareService.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/oauth/oauthProviderLogout.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/oauth/oauthService.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/oauth/oauthUnauthorizedRequest.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/oauth/repo/oauthCredentialRepo.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/official-mcp/officialMcpCredentials.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/usage-stats/providers/providerBalanceTargetResolver.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/services/src/usage-stats/usageStatsService.ts | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/zcode-cua/broker-helper-health.js | no | 0 | 0 | 1 | 3261 | 3261 |
| packages/shared/src/workspaceFileEntriesCodec.ts | no | 0 | 0 | 2 | 683 | 683 |
| packages/shared/src/workspaceFileSearch.ts | no | 0 | 0 | 2 | 683 | 683 |
| packages/services/src/bigmodel/codingPlanEntitlement.ts | yes | 0 | 0 | 1 | 568 | 568 |
| packages/services/src/bigmodel/teamPlanApiKey.ts | yes | 0 | 0 | 1 | 568 | 568 |
| packages/services/src/coding-plan-subscription/bigmodelCodingPlanSubscriptionProvider.ts | yes | 0 | 0 | 1 | 568 | 568 |
| packages/services/src/model-provider/bigmodelStartPlanZcodeJwt.ts | yes | 0 | 0 | 1 | 568 | 568 |
| packages/services/src/model-provider/zaiStartPlanBilling.ts | yes | 0 | 0 | 1 | 568 | 568 |
| packages/services/src/window-project-directory/contract.ts | no | 0 | 0 | 2 | 543 | 543 |
| packages/services/src/window-project-directory/index.ts | no | 0 | 0 | 1 | 416 | 416 |
| packages/zcode-cua/pip-session-node.js | no | 0 | 0 | 1 | 285 | 285 |
| packages/rpc/src/proxy-channel.ts | no | 0 | 0 | 1 | 48 | 48 |

## What the service files use of the modules with no full stand-in

Every name and member, with counts and the first three uses: lanes/t24/replacement-needs.tsv (125 rows, 19 modules). All ledger files of crate zc-services are read, ported ones too. A call site is `x(..)` or `new X(..)`; other uses are references, types, extends and re-exports. Methods called on an OBJECT that a module returned are not followed. Rests on names (tokens), not on the TypeScript compiler.

| module | verdict | files | imported names (default and * count as one each) | call sites | most called (sites) | what the port lacks (run 4, by names) |
|---|---|---|---|---|---|---|
| node:path | PARTLY | 101 | 12 | 679 | join 361, resolve 107, dirname 75, isAbsolute 41, basename 35, relative 21, normalize 8, win32.join 8 | join, sep, delimiter, win32 (Rust std path); NOTE zc-core is not a foundation crate and zc-services does not depend on it |
| node:fs/promises | PARTLY | 77 | 28 | 435 | readFile 74, mkdir 72, stat 49, rm 44, readdir 40, lstat 33, writeFile 28, realpath 21 | mkdir, readdir, stat, lstat, rm, rename, cp and the other plain calls (Rust std fs); glob is zc-libs/src/glob.rs |
| node:crypto | PARTLY | 52 | 6 | 107 | randomUUID 57, createHash 40, randomBytes 7, createCipheriv 1, createDecipheriv 1, timingSafeEqual 1 | createHash (the port calls the ring crate directly, no module); timingSafeEqual is timing_safe_equal in zc-libs/src/timing_safe.rs |
| node:fs | PARTLY | 39 | 19 | 98 | existsSync 51, readFileSync 11, mkdirSync 7, accessSync 7, writeFileSync 5, chmodSync 3, renameSync 3, createReadStream 2 | existsSync, statSync, mkdirSync, rmSync, chmodSync and the other plain calls (Rust std fs); watch; streams |
| node:os | PARTLY | 33 | 9 | 48 | homedir 30, tmpdir 5, release 4, platform 3, arch 2, os.cpus 1, type 1, userInfo 1 | tmpdir, platform, arch, release, type, version, cpus (node_platform exists in zc-adapters, not a foundation crate) |
| node:sqlite | PARTLY | 24 | 3 | 8 | DatabaseSync 7, backup 1 | no DatabaseSync module in the foundation crates; zc-services depends on rusqlite itself; SqliteDb is in zc-adapters, on which it does not depend |
| node:child_process | PARTLY | 18 | 8 | 15 | spawn 6, execFile 4, execFileSync 2, spawnSync 2, fork 1 | fork (a child with the Node IPC channel); found by the check of 10 STANDS rows |
| node:util | NONE FOUND | 5 | 2 | 6 | promisify 5, isDeepStrictEqual 1 | isDeepStrictEqual, promisify (in Rust: equality of values; no promises to make) |
| node:module | NONE FOUND | 3 | 1 | 1 | createRequire 1 | createRequire (loading a JavaScript module at run time) |
| node:net | PARTLY | 2 | 2 | 2 | Socket 1, createConnection 1 | Socket and raw connections (Rust std net) |
| node:readline | NONE FOUND | 2 | 1 | 2 | createInterface 2 | createInterface (Rust std BufRead lines; no module of the port) |
| node:stream | NONE FOUND | 2 | 1 | 1 | Readable.from 1 | Readable (Rust std io Read) |
| node:zlib | NONE FOUND | 2 | 3 | 1 | createGunzip 1 | gzip, gunzip, createGunzip (only a raw deflate inside zc-libs/src/zip.rs, not public) |
| node-forge | NONE FOUND | 1 | 1 | 5 | forge.md.sha256.create 1, forge.pki.certificateToPem 1, forge.pki.createCertificate 1, forge.pki.privateKeyToPem 1, forge.pki.rsa.generateKeyPair 1 | pki and md (certificate making); tls.rs only consumes certificates |
| node:buffer | PARTLY | 1 | 1 | 3 | Buffer.from 3 | no Buffer type (Vec of bytes in Rust) |
| chokidar | NONE FOUND | 1 | 2 | 1 | watch 1 | a file watcher; no watcher or inotify in the foundation crates |
| node:stream/promises | NONE FOUND | 1 | 1 | 1 | pipeline 1 | pipeline (Rust std io copy) |
| vitest | NONE FOUND | 1 | 1 | 1 | afterEach 1 | a test helper among the sources (afterEach); Rust has its own test harness |
| node:tls | PARTLY | 1 | 1 | 0 | none called (types or references only) | rootCertificates (the root set is used inside; no list is handed out) |

### What the service does with the five most used (by files; one Read of at most 60 lines each, lanes/t24/tools/needs-notes.tsv)

- node:path (heaviest: packages/services/src/skills/skillsService.ts, 52 sites in lines 50 to 1232): Builds paths under storage and plugin roots (join), and confines a configured relative path to a root: isAbsolute rejects, then resolve, relative and a check for ".." with sep (read: skillsService.ts 660 to 719).
- node:fs/promises (heaviest: packages/services/src/plugin-sync/pluginSyncService.ts, 27 sites in lines 141 to 1137): Reads and atomically rewrites JSON config files (mkdir recursive, writeFile of a temp file with a file mode, rename) and probes paths with lstat (read: pluginSyncService.ts 1080 to 1139).
- node:crypto (heaviest: packages/services/src/bots/botsService.ts, 18 sites in lines 438 to 8754): Makes a random id for a bot's private chat binding with randomUUID (read: botsService.ts 1280 to 1339; the other names were not read at their sites).
- node:fs (heaviest: packages/services/src/data-root/ownership.ts, 12 sites in lines 38 to 140): Synchronous checks and moves of the data root: existsSync, renameSync to a time-stamped backup name, readFileSync of the old settings file (read: ownership.ts 90 to 149).
- node:os (heaviest: packages/services/src/feedback/feedbackService.ts, 5 sites in lines 54 to 59): Describes the machine for a feedback report: type, platform, release and arch (read: feedbackService.ts 30 to 89).

Occurrences of an imported name that a local parameter or declaration of the same name hides are not counted: 10 (rule by tokens, not by the compiler).
