# Lane t20 STATUS (run 1, 2026-12-21)

Statement gates (R-T10-12): none.

## Files (15 skeletons + context/index.rs)

| file | TS lines | state |
|---|---|---|
| context/git_snapshot.rs | 185 | done; probe 8/8 rows equal |
| mailbox/index.rs | 80 | done; probe 10/10 |
| logging/serialize.rs | 170 | done; probe 28/28 |
| logging/retention.rs | 204 | done; probe 6/6 |
| logging/index.rs | 249 | done; probe 9/9 |
| commands/roots.rs | 138 | done; covered by commands probe (10 root rows) |
| commands/index.rs | 409 | done; probe 31/31 rows (10 root + 9 command + 6 diagnostic + 1 total + 5 load) |
| workflow/index.rs | 329 | done; probe 45/45 |
| image/image_budget.rs | 53 | done; image_small_probe 18/18 rows (12 fits, 6 validate) |
| image/webp_passthrough.rs | 29 | done; image_small_probe 4/4 webp rows |
| image/jimp_media.rs | 49 | done; image_small_probe 19/19 rows (10 normalize, 9 output) |
| image/jimp_compression.rs | 371 | done (run 2); jimp_compression_probe 17 prep rows: 16 equal, 1 codec row (see deviations); 8/8 fixture rows |
| image/index.rs | 80 | done (run 2); jimp_compression_probe 8 resize rows: 6 equal, 2 error rows differ by the declared deviation |
| pdf/index.rs | 290 | done (run 2); pdf_probe 145/145 lines equal (13 count, 29 render, call and left rows) |
| context/index.rs | (earlier run) | only change this run: the `.zcodium` literal is now `zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME` (R-ROOT-1) |

## Probes (lanes/t20/*_probe.ts, run with `HOME=$PWD/lanes/t20/scratch/home ./x js ...`)

- git_snapshot_probe.ts: 8 cases (not a repo, empty repo, clean 7 commits, dirty, origin/master, origin HEAD -> trunk on branch feature/x, status over 2000 chars, missing cwd). Fixed identity and dates make hashes equal.
- mailbox_probe.ts: 10 calls, tree printed after each.
- serialize_probe.ts: 10 redact, 11 error, 4 entry (+console line), 3 strip.
- retention_probe.ts: needs `TZ=Europe/Berlin` (a fixture zone since lane t18 run 20; the instant of "3.9 days, local date" moved with it, so that the local date still differs from the UTC date); 5 cleanups + missing dir. deletedFiles printed sorted (readdir order).
- logging_probe.ts: needs `TZ=Europe/Berlin`; Date fixed by a subclass; 4 file lines, 4 console lines, logDir.
- commands_probe.ts: tree with symlinks, BOM, uppercase .MD, namespaces, disabled path; diagnostics sorted.
- workflow_probe.ts: 45 rows (stores and definitions).
- Probes that import modules with `@zcode/*` dependencies import from `ref/ZCodium-build` (identical to Source_Examples: `diff -rq` of adapters/src is empty), where the workspace packages are linked.

## Deviations (all in the file headers)

- Blocking std::fs instead of promises everywhere; OS error text instead of node's `EACCES: ...` text.
- git_snapshot: extra env seam `resolve_git_snapshot_with_env` (tests pass GIT_CEILING_DIRECTORIES).
- mailbox: envelope keeps only the contract's six keys.
- serialize: thrown values are JSON (`serialize_log_error`) or Rust errors (`serialize_std_error`, name "Error", source chain as cause); no circularity possible.
- retention/logging: zone is an option `tz` (default `Tz::local()`), time is a `Clock`; the timer is `Clock::schedule` and the returned `Scheduled` cancels on drop (call `detach()` for the original's fire-and-forget); cleanup runs on a registry thread.
- Logged contexts: the contract `LogContext` serializes its ten typed keys first, then the rest (the original keeps call order). Only visible when a logger serializes the context object itself; `NodeFileLogger` strips the reserved keys, so its file lines are equal.
- commands: `localeCompare` is a local pinned approximation (ICU ASCII punctuation order from lanes/t8/step18_probe.ts, then digits, then letters). The contract `CustomCommandRoot` serializes `namespace` first and `CustomCommandDiagnostic` in code, severity, message, path, commandName order; the original's object key orders differ (path, scope, source, priority, namespace / alphabetical). Probe rows are printed in the original's order for roots (test rebuilds that order) and in the contract order for diagnostics.
- commands: a cancelled token answers PortError::Failed "Custom command operation cancelled" (the original's Error).
- workflow: events, graph records and snapshots are written from the typed value (contract struct key order); the original writes the object as given. Validation is zod3 (R-SCHEMA-1); zod and JSON error messages differ from the original (names ZodError / SyntaxError are kept). Unparseable rows of index.json are skipped. Aborts answer PortError::Cancelled.
- R-ROOT-1: `.zcodium` is never written as a literal; commands/roots.rs (USER_ZCODE_DIR), logging/index.rs (get_default_log_dir), workflow/index.rs (get_default_workflow_root), context/index.rs use `zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME`. commands tests translate probe rows through `with_data_root`.

## Run 2 (2026-12-21): image ladder adapter, image port, PDF port

Probes:
- jimp_compression_probe.ts (writes its own .out and the input images to lanes/t20/fixtures/,
  which the Rust tests include_bytes): 8 fixture rows, 3 jpegdefault rows (Jimp's JPEG without
  options is quality 100, the `zc_libs` DEFAULT_JPEG_QUALITY), 17 prep rows, 8 resize rows, and
  `call` rows (every getBuffer of the ladder in order; informational, the `zc_libs` trace is
  private to its tests).
- pdf_probe.ts: fake ExecutionPort with scripted results that writes the scripted page files;
  145 lines (count, render, call, left), all equal in pdf/index.rs tests.

zc_libs::image check: the ladder agrees with jimp-compression.ts by reading and by probe on
16 of 17 prep rows (strategy, media type, dimensions, resized, original facts, errors),
including the PNG one-shot rule (rows png-oversize-solid / png-oversize-noise: an oversized PNG
goes straight to JPEG 100x50, no `resized` PNG) and the fallback edges that stay at the image
size (too-large: 6 q20 encodes at 64x64). No difference of zc_libs from the original was found
other than codecs. Row jpeg-within-tight: Jimp's q20 JPEG of 300x150 is 2497 bytes under a
2500 budget; the `image` crate's is larger, so the Rust ladder takes the original's next step
(225x113 jpeg-quality). That is a codec difference, not a ladder difference.

Deviations (also in the file headers):
- jimp_compression.rs / index.rs: codecs are the `image` crate's (bytes, transformedSizeBytes,
  compressed may differ; near-threshold budgets may stop one ladder step later or earlier);
  cancellation is ImageProcessorFailure::Cancelled; limits are i64.
- index.rs resizeToFit: the original throws plain Errors; here a bad maxDimension is code
  invalid_request (same message) and undecodable data is processing_failed "Unable to decode
  image data" (original: "Could not find MIME for Buffer", no code).
- pdf/index.rs: PdfDocumentPortError has no cause (causes dropped); a PortError from
  ExecutionPort.run is mapped (Cancelled -> cancelled with the step's message, else
  process_failed with its text) where the original lets the raw rejection through; mkdtemp is
  create_dir of `zcode-read-pdf-` + 6 random alphanumerics (ring), default root
  std::env::temp_dir(); the cancel token is checked between page file reads.
- Nothing of pdf/index.rs is left unported: the original has no PDF library dependency (it
  shells out to Poppler through ExecutionPort).

Public surface added: `image::create_jimp_image_processor_adapter() -> JimpImageProcessorAdapter`
(ImageProcessorPort), `image::jimp_compression::prepare_jimp_image_for_model(&req, &cancel)`,
`pdf::create_poppler_pdf_document_adapter(PopplerPdfDocumentAdapterOptions { execution_port:
Arc<dyn ExecutionPort>, temp_root: Option<PathBuf> })` (PdfDocumentPort).

## Requests

- zc-contracts `interfaces/image_processor_port.rs`: `ImagePrepareForModelRequest` / `ImageResizeRequest` hold `maxDimension`, `maxBase64Bytes`, `maxRawBytes`, `maxTokens` as `i64`; the original's contract (`image-processor.port.ts`) types them `number`, and image-budget.ts applies `Math.floor` and `Number.isFinite` to them. A fractional or non-finite limit cannot reach the port. Nothing is gated: with integers the code path is the same.

## Public surface for a host

- Git facts: `context::git_snapshot::resolve_git_snapshot(cwd, &clock) -> GitSnapshot`.
- Mailbox (SessionMailboxPort): `mailbox::create_node_session_mailbox_adapter(NodeSessionMailboxOptions { root_dir })`.
- Logger (LoggerFactory): `logging::create_node_logger_factory(NodeLoggerFactoryOptions { env, log_dir, min_level, console, include_error_stack, redactor, clock, tz })`; then `.schedule_log_retention_cleanup(NodeLogRetentionScheduleOptions::default())` (keep or `detach()` the timer).
- Custom commands (CustomCommandPort): `commands::index::create_node_custom_command_adapter(NodeCustomCommandAdapterOptions { roots: CustomCommandRootResolutionOptions {..}, disabled_paths })`.
- Workflow (WorkflowStorePort / WorkflowDefinitionStorePort): `workflow::create_node_workflow_store(NodeWorkflowStoreOptions { root_dir })`, `workflow::create_node_workflow_definition_store(NodeWorkflowDefinitionStoreOptions { definitions_dir, root_dir })`.

- (run 2, optional) zc-libs `image.rs`: `compress_traced` is private to its tests; making a
  traced entry point public would let the adapter compare the ladder's encode sequence with the
  probe's `call` rows step by step (today only the final candidate is compared).
- (run 2) lanes/t20/fixtures/noise1200x600.png is 2463245 bytes (an incompressible image the
  big-noise-fallback row needs); the coordinator decides whether to commit it.

## Resume here (after run 2)

All 15 skeleton files of lane t20 are done. Nothing left in the lane's order list.

## Resume here (run 1, historical)

Image group (order item 5): image/jimp_compression.rs and image/index.rs (the three small image
files are done; their `image_small_probe.ts` is the model for probes there). Note: `crates/zc-libs/src/image.rs` already ports the whole ladder
(`compress_for_model_cancellable`, `resize_to_fit_with`, `scale_to_fit_size`, budgets, WebP
passthrough). Check it against jimp-compression.ts (in particular the PNG one-shot rule
`preserveSourceFormatAfterInitialAttempt`), then write the five adapter files as the mapping of
the contract's `ImageProcessorPort` onto it. Plan for the proof: a probe that wraps jimp's
`getBuffer` to record every candidate (w, h, mime, quality, byteLength) plus the result, and a
Rust test with a scripted codec returning those byte lengths, so the ladder's decisions compare
exactly; real-codec rows compare dimensions, format and strategy only. Then pdf/index.rs.
