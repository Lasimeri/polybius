# Port sheet: feedback (file layers 0 to 3)

Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.

- Files in the ledger: 6, lines: 1903 (service-order.tsv gives the node 1903 lines); files of the node in no ledger row: 0.
- MISSING TODAY: 4 skeleton files (crates/zc-services/src/descriptors.rs, crates/zc-services/src/providers/api/network_error_classifier.rs, crates/zc-services/src/providers/api/request_id_headers.rs, crates/zc-services/src/runtime_tools/client_platform.rs); 1 outside modules with no replacement (node:stream/promises).
- Lines of files that wait on neither (through this directory's own files too): 115.

## Port order (by FILE layer, then by importers in the package, lanes/t25)

1. packages/services/src/feedback/feedbackLogArchive.ts (file layer 0)
2. packages/services/src/feedback/feedback.ts (file layer 1)
3. packages/services/src/feedback/compactLogArchive.ts (file layer 1)
4. packages/services/src/feedback/feedbackLocalTicketStore.ts (file layer 1)
5. packages/services/src/feedback/feedbackHttpClient.ts (file layer 2)
6. packages/services/src/feedback/feedbackService.ts (file layer 3)

## packages/services/src/feedback/feedback.ts

(a) 67 lines; ledger id 2126; Rust file crates/zc-services/src/feedback/feedback.rs (skeleton)

(b) exports (kind name line):
- interface FeedbackUploadProgress 14
- interface FeedbackCreateOptions 21
- interface IFeedbackService 25
- constant IFeedbackService 67

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: type Event
- packages/services/src/descriptors.ts -> crates/zc-services/src/descriptors.rs [skeleton]: createServiceDescriptor
- packages/shared/src/channels.ts -> crates/zc-shared/src/channels.rs [ported]: ServiceChannels
- packages/shared/src/feedback.ts -> crates/zc-shared/src/feedback.rs [ported]: type CreateFeedbackTicketInput, type FeedbackAttachment, type FeedbackAttachmentKind, type FeedbackComment, type FeedbackListQuery, type FeedbackListResult, type FeedbackTicketDetail
- packages/shared/src/index.ts -> crates/zc-shared/src/index.rs [ported]: (whole module)

(d) tests that import it (path, lines, cases):
- packages/ui/test/featureRequestDialog.test.ts, 154, 4
- packages/ui/test/feedbackBackgroundUploadIndicator.test.ts, 271, 8
- packages/ui/test/feedbackCenter.test.ts, 93, 5
- packages/ui/test/feedbackProcessView.test.ts, 61, 1
- packages/ui/test/feedbackSubmissionJob.test.ts, 721, 13
- packages/ui/test/feedbackSubmitForm.test.ts, 282, 10
- packages/ui/test/feedbackSubmitFormRetry.test.ts, 389, 3
- packages/ui/test/feedbackSupplementComposer.test.ts, 68, 2
- packages/ui/test/feedbackTicketDetail.test.ts, 98, 3
- packages/ui/test/feedbackTicketDetailCopyState.test.ts, 65, 1
- packages/ui/test/feedbackTicketsView.test.ts, 96, 3

(e) what it does to the world (calls):
- none counted

## packages/services/src/feedback/feedbackHttpClient.ts

(a) 1091 lines; ledger id 2127; Rust file crates/zc-services/src/feedback/feedback_http_client.rs (skeleton)

(b) exports (kind name line):
- class FeedbackUploadCanceledError 134; public methods: constructor
- class FeedbackHttpClient 302; public methods: comment, constructor, create, get, list, uploadFile

(c) leans on:
- packages/services/src/logger/serviceLogger.ts -> crates/zc-services/src/logger/service_logger.rs [ported]: createServiceLogger, type ServiceLogger
- packages/services/src/providers/api/networkErrorClassifier.ts -> crates/zc-services/src/providers/api/network_error_classifier.rs [skeleton]: getNetworkErrorCodes, isRetryableConnectionEstablishmentError
- packages/services/src/providers/api/requestIdHeaders.ts -> crates/zc-services/src/providers/api/request_id_headers.rs [skeleton]: withRequestIdHeaderRecord
- packages/services/src/runtime-tools/clientPlatform.ts -> crates/zc-services/src/runtime_tools/client_platform.rs [skeleton]: resolveClientConfigPlatform
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient, type ApiRequestInit
- packages/shared/src/feedback.ts -> crates/zc-shared/src/feedback.rs [ported]: type CreateFeedbackTicketInput, type FeedbackAttachment, type FeedbackAttachmentKind, type FeedbackComment, type FeedbackCommentAttachment, type FeedbackDeviceInfo, type FeedbackListQuery, type FeedbackListResult, type FeedbackTicketDetail, type FeedbackTicketEvent, type FeedbackTicketFramework, type FeedbackTicketSeverity, type FeedbackTicketStatus, type FeedbackTicketSummary, type FeedbackTicketType
- packages/shared/src/feedbackPrivacy.ts -> crates/zc-shared/src/feedback_privacy.rs [ported]: redactFeedbackText
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- outside node:crypto [PARTLY crates/zc-libs/src/ids.rs]: randomUUID
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: createReadStream
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: stat
- outside node:http [STANDS crates/zc-net/src/server.rs]: request
- outside node:https [STANDS crates/zc-net/src/client.rs]: request
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: extname

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 2: createReadStream 1, stat 1
- timers 1: setTimeout 1
- environment 3: process.env 1, process.platform 1, process.version 1
- clock 5: Date.now 3, new Date() 2

## packages/services/src/feedback/feedbackLocalTicketStore.ts

(a) 115 lines; ledger id 2128; Rust file crates/zc-services/src/feedback/feedback_local_ticket_store.rs (skeleton)

(b) exports (kind name line):
- class FeedbackLocalTicketStore 15; public methods: constructor, list, upsert

(c) leans on:
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getFeedbackRootDir
- packages/shared/src/feedback.ts -> crates/zc-shared/src/feedback.rs [ported]: type FeedbackListQuery, type FeedbackTicketStatus, type FeedbackTicketSummary
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, readFile, writeFile
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: dirname, join

(d) tests that import it (path, lines, cases):
- packages/services/test/feedbackLocalTicketStore.test.ts, 84, 2

(e) what it does to the world (calls):
- file system 3: mkdir 1, readFile 1, writeFile 1

## packages/services/src/feedback/feedbackLogArchive.ts

(a) 318 lines; ledger id 2129; Rust file crates/zc-services/src/feedback/feedback_log_archive.rs (skeleton)

(b) exports (kind name line):
- interface FeedbackLogSource 12
- function createFeedbackDiagnosticArchive 158

(c) leans on:
- packages/shared/src/feedbackPrivacy.ts -> crates/zc-shared/src/feedback_privacy.rs [ported]: redactFeedbackText
- packages/shared/src/version.ts -> crates/zc-shared/src/version.rs [ported]: ZCODE_COMMIT, ZCODE_VERSION
- outside node:fs [PARTLY crates/zc-libs/src/fsx.rs]: constants, createWriteStream
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: lstat, mkdir, mkdtemp, open, readdir, realpath, rm, stat
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: arch, platform, release
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join, posix
- outside node:stream/promises [NONE FOUND]: pipeline
- outside yazl [STANDS crates/zc-libs/src/zip.rs]: ZipFile

(d) tests that import it (path, lines, cases):
- packages/services/test/compactLogArchive.test.ts, 423, 7

(e) what it does to the world (calls):
- file system 12: ZipFile 1, createWriteStream 1, lstat 2, mkdir 1, mkdtemp 1, open 1, readdir 1, realpath 2, rm 1, stat 1
- environment 4: arch 1, platform 1, process.version 1, release 1
- clock 1: new Date() 1

## packages/services/src/feedback/compactLogArchive.ts

(a) 33 lines; ledger id 2125; Rust file crates/zc-services/src/feedback/compact_log_archive.rs (skeleton)

(b) exports (kind name line):
- function prepareCompactLogArchive 11
- function cleanupLogArchive 31

(c) leans on:
- packages/services/src/feedback/feedbackLogArchive.ts -> crates/zc-services/src/feedback/feedback_log_archive.rs [skeleton]: createFeedbackDiagnosticArchive
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getAppConfigDir, getFeedbackLogArchiveDir
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: rm
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: join

(d) tests that import it (path, lines, cases):
- packages/services/test/compactLogArchive.test.ts, 423, 7

(e) what it does to the world (calls):
- file system 1: rm 1

## packages/services/src/feedback/feedbackService.ts

(a) 279 lines; ledger id 2130; Rust file crates/zc-services/src/feedback/feedback_service.rs (skeleton)

(b) exports (kind name line):
- interface CreateFeedbackServiceOptions 25
- function createFeedbackService 63

(c) leans on:
- NO LEDGER ROW: packages/rpc/src/foundation.ts: Emitter
- NO LEDGER ROW: packages/services/src/credential/credential.ts: type ICredentialService
- packages/services/src/feedback/compactLogArchive.ts -> crates/zc-services/src/feedback/compact_log_archive.rs [skeleton]: cleanupLogArchive, prepareCompactLogArchive
- packages/services/src/feedback/feedback.ts -> crates/zc-services/src/feedback/feedback.rs [skeleton]: type FeedbackUploadProgress, type IFeedbackService
- packages/services/src/feedback/feedbackHttpClient.ts -> crates/zc-services/src/feedback/feedback_http_client.rs [skeleton]: FeedbackHttpClient, FeedbackUploadCanceledError
- packages/services/src/feedback/feedbackLocalTicketStore.ts -> crates/zc-services/src/feedback/feedback_local_ticket_store.rs [skeleton]: FeedbackLocalTicketStore
- NO LEDGER ROW: packages/services/src/oauth/oauth.ts: type IOAuthService
- packages/services/src/paths.ts -> crates/zc-services/src/paths.rs [ported]: getFeedbackAttachmentDir
- packages/shared/src/api.ts -> crates/zc-shared/src/api.rs [ported]: type ApiClient
- packages/shared/src/feedback.ts -> crates/zc-shared/src/feedback.rs [ported]: type FeedbackDeviceInfo
- packages/shared/src/officialPlatformPolicy.ts -> crates/zc-shared/src/official_platform_policy.rs [ported]: assertOfficialServiceRemoved
- packages/shared/src/version.ts -> crates/zc-shared/src/version.rs [ported]: ZCODE_BUILD_TIME, ZCODE_COMMIT, ZCODE_VERSION
- packages/shared/src/zcodeEndpoint.ts -> crates/zc-shared/src/zcode_endpoint.rs [ported]: buildRuntimeZCodeApiUrl
- outside node:path [PARTLY crates/zc-core/src/tool/path_normalization.rs]: basename, join
- outside node:fs/promises [PARTLY crates/zc-libs/src/fsx.rs]: mkdir, mkdtemp, rm, writeFile
- outside node:os [PARTLY crates/zc-libs/src/fsx.rs]: arch, platform, release, type

(d) tests that import it (path, lines, cases):
- none found

(e) what it does to the world (calls):
- file system 4: mkdir 1, mkdtemp 1, rm 1, writeFile 1
- environment 8: arch 1, osType 1, platform 1, process.env 2, process.version 1, release 2
