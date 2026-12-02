# Lane t6 status: the runtime's helpers, ported one to one

Legend: `done` = zero diagnostics of lane t6 in the file (check + clippy), fmt applied, its
tests pass; `written, not compiled (wrapped)` = body inside `#[cfg(any())] mod unverified { }`
(coordinator rule 2026-12-02; unwrap = delete the two wrapper lines after the `//!` text and the
last line `} // mod unverified`, then `./x fmt-mine` re-indents); `blocked: <item>` = needs an
item of another lane that does not exist yet.

Probes (expected values of every test that is not a ported test of the original):
`./x js lanes/t6/batch1_probe.ts`, `./x js lanes/t6/batch2_probe.ts`; from run 2 on, probes run
with the working directory `lanes/t6/scratch`: `cd lanes/t6/scratch && ../../../x js
<absolute path of lanes/t6/batch3_probe.ts>` (likewise batch4_probe.ts).

## Files (state at the end of run 1, 2026-12-02)

| file | state |
|---|---|
| data.rs | done (3 tests) |
| project.rs | done (3 tests) |
| attachment_data_url.rs | done (3 tests) |
| attachment_pdf.rs | done (2 tests) |
| attachment_video.rs | done (2 tests) |
| conversation_quotes.rs | done (9 tests, 6 ported from tests/conversation-quotes.test.ts) |
| official_cua_media.rs | done (2 tests) |
| model_anomaly.rs | done (4 tests) |
| provider_business_error.rs | done (2 tests) |
| media_capability.rs | done (6 tests, ported from tests/media-capability.test.ts) |
| tool_result_media_persistence.rs | done (4 tests, 3 ported) |
| model_tool_call_validation.rs | done (4 tests, ported) |
| persisted_remote_session_path_repair.rs | done (7 tests, ported) |
| commands.rs | done (2 tests) |
| context_usage_breakdown.rs | done (2 tests) |
| turn_file_changes.rs | done (1 test) |
| attachment_image.rs | done (2 tests) |
| compact_media.rs | done (1 test) |
| tool_allowlist.rs | done (3 tests) |
| model_errors.rs | done (7 tests) |
| media_attachment_path.rs | done (4 tests, ported from tests/media-capability.test.ts) |
| index.rs | partial (compiles): one `pub use` per ported barrel entry; the missing entries are named in its header and are added when their files are ported |
| attachment_artifacts.rs | done (3 tests, probe batch3) |
| attachment_placeholder.rs | done (1 test, 8 probe rows) |
| attachment_path_reference.rs | done (3 tests, probe batch3) |
| tool_result.rs | done (6 tests: 2 ported from tests/tool-result-error.test.ts with its 6 assertions, 4 from probe batch3; the `stringifyToolResultOutput` cases of tests/tool-executor-error.test.ts need lane t7's tool/executor/errors.rs and are left to the integration lanes) |
| steering.rs | done (3 tests, probe batch3) |
| permission_broker.rs | written, not compiled (wrapped); WAITS ON lane t8 part 4: `PermissionBrokerOptionalMethod` + `PermissionBrokerPort::implements` (R-T6-1); no test yet (pin with a probe on unwrap) |
| attachment_media_resolver.rs | done (2 tests, 20 rows of probe batch4; the probe row "pdf too large read" is not pinned: the probe's `createFileSystemError` came from a second copy of the contracts module, which the original's `isFileSystemPortError` did not recognise, so the original printed the read-failure placeholder) |
| attachments.rs | done (2 tests: 9 summary rows, 15 resolve rows, 2 thrown messages, the 2 binary writes; probe batch4; the local text-file read through `readTextFileForModel` is not pinned, its fake would re-test lane t3's read_text) |
| conversation.rs | blocked: agent/message_history.rs (RuntimeMessageEntry, buildUserMessageEntries, ...), system_reminder/prompt_attachment.rs, `RunModelTextRequestOptions` (types.rs, not ported by t5 yet) |
| media_budget.rs | blocked: conversation.rs (`findLatestRealUserMessageIndex`) |
| media_observability.rs | blocked: media_budget.rs (`MediaBudgetProjection`) |
| provider_entry_origins.rs | blocked: agent/message_history.rs |
| provider_mid_conversation_system.rs | blocked: agent/message_history.rs |
| provider_request_messages.rs | blocked: agent/message_history.rs |
| runtime_provider_request_messages.rs | blocked: agent/message_history.rs, tool/search/exposure.rs, provider_request_messages.rs |
| project_memory.rs | written, not compiled (wrapped); WAITS ON lane t8 part 5: `memory/project_root.rs` `resolve_project_memory_root(&ProjectMemoryRootInput { cli_storage_root, workspace_identity, workspace_path })` (predicted names; adjust on unwrap); no test yet |
| gen_ui_output.rs | written, not compiled (wrapped); WAITS ON lane t5: `AgentRuntimeInternal` (runtime/internal.rs is wrapped) fields `config`, `workspace_root`, `session_id`, `file_system_port`, `root_trace_context`; no test yet |
| permission_grant_resume.rs | written, not compiled (wrapped); WAITS ON lane t5: `AgentRuntimeInternal` fields `last_permission_grant_id`, `session_store`, `session_id`, `logger`; no test yet |
| turn_errors.rs | blocked: runtime/internal.rs, errors/error_payload.rs |
| streaming_tool_ledger.rs | blocked: runtime/internal.rs |
| child_client_ports.rs | done (2 tests, probe batch3) |
| runtime_tools.rs | blocked: runtime/internal.rs, methods files, project_memory.rs |
| project_memory_agent.rs | blocked: runtime/internal.rs, agent/message_history.rs, runtime_provider_request_messages.rs |
| project_memory_dream.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_extraction.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_recall.rs | blocked: runtime/internal.rs, memory/*, agent/message_history.rs |

Totals (end of run 2): 29 of 48 done (95 tests), index.rs partial (now also re-exports
attachments, child_client_ports, steering, tool_result), 4 written and wrapped (permission_broker,
project_memory, gen_ui_output, permission_grant_resume), 14 skeletons.

State of the blockers at the end of run 2 (2026-12-02): runtime/internal.rs and
agent/message_history.rs exist but are wrapped (lane t5, `WAITS ON` in their headers);
memory/project_root.rs, errors/error_payload.rs, tool/search/exposure.rs and the permission port
change are lane t8's parts 3 to 7, not written; system_reminder/prompt_attachment.rs is t8's part
1 ("written, not compiled"). Still skeletons and blocked: conversation, media_budget,
media_observability, provider_entry_origins, provider_mid_conversation_system,
provider_request_messages, runtime_provider_request_messages (all through
agent/message_history.rs), turn_errors (internal.rs, errors/error_payload.rs),
streaming_tool_ledger, runtime_tools, project_memory_agent, project_memory_dream,
project_memory_extraction, project_memory_recall (internal.rs, memory/*).

## Decisions (binding for the rest of the lane)

- `unknown` thrown values and records are `serde_json::Value` (PORTING section 4), in the JSON
  form of contracts `ModelStreamEvent::Error`: an `Error` is an object with string `name` and
  `message`; `isCoreError` is such an object that also has `type` and `code`.
  `normalize_stream_error` returns the runtime's `RuntimeError` (types.rs).
- A plain thrown `Error` without a cause, where the function's other failures are port
  failures, is `PortError::failed(message)`; with a cause it is `RuntimeError` with `cause`.
- Functions that only throw a `CoreError` return `Result<_, Box<CoreError>>` (clippy
  `result_large_err`, the crate's convention); functions that build the error the original
  throws return it (`throw_invalid_runtime_tool_name`, `finalize_suspicious_empty_model_result`).
- A structural TS interface that runtime state satisfies is a trait of accessors
  (`RepeatedToolCallWarningState`); a `Pick<Port, ...>` with an optional method is a narrow
  trait with a blanket impl for the full port (`RemoteSessionPathRepairStore`).
- `Partial<ModelAnomalyGuardConfig>` is `ModelAnomalyGuardConfigPatch` (the type of
  `AgentRuntimeConfig.model_anomaly_guard` in types.rs).
- JS `Set<number>` of indexes is `BTreeSet<usize>`; JS `Map` keyed by a block object is keyed by
  the block's index.

## Deviations from one to one (each also in the file's `//!` text)

- tool_result: `ToolExecutionResult.output` is a `Value` (lane t7) without `undefined`, so the
  original's `output === undefined` -> `""` branch has no Rust input (`null` prints `"null"` as in
  the original); `stringifyForEstimation`'s `catch` / `String(value)` fallbacks have no Rust input;
  `findParallelGroupIndex` keeps the `-1` (returns `i64`).
- steering: `previewInput` cutting an astral character keeps U+FFFD where the original keeps a
  lone surrogate (a Rust `String` cannot hold one; zc_json::utf16::slice).
- attachment_media_resolver, attachments: `attachment.path!` is the path or `""` (no panic).
- attachment_path_reference: `video_mime_text` (the string of a `ReadVideoMimeType`, which has
  no string accessor) is an added private helper, `pub(crate)` for attachment_media_resolver.
- gen_ui_output (wrapped): a thrown `SharedError` or file system error becomes
  `RuntimeError::new(message)`, so its JS error name is not kept.

- model_tool_call_validation: a tool call name is a `String`, so the original's rows for a name
  that is `undefined`, `null`, a number or an object have no Rust input (test rows 3 to 6 of
  `rejects non-recoverable model tool identity` not ported); `requireRuntimeToolCallName` takes
  the id and name as two strings.
- media_attachment_path: the store calls run one after the other instead of `Promise.all`; with
  several failures the first in message order is returned.
- tool_allowlist: `resolveRuntimeDynamicWorkflowToolsIncluded({config, activated})` takes the
  two values as two parameters.
- turn_file_changes: `localeCompare` on paths is the ICU root order of ASCII (same approximation
  as `zc_shared::plugin_store_ordering`), via a private `locale_compare`.
- official_cua_media: `zc_cua`'s credential check finds nothing in this edition, so the CUA
  image-reference path never fires (control flow kept).
- index.rs: rustfmt sorts the `pub use` lines; entries of skeleton modules are left out until
  ported (a glob re-export of an empty module is an unused-import error).
- Duplication to resolve later: lane t2's `methods/compact_summary_model_request.rs` keeps its
  own `is_model_context_exceeded_marker` / `_message` / `_error` because model-errors.ts was not
  ported; model_errors.rs now has the original ones.
