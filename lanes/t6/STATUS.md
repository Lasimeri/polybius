# Lane t6 status: the runtime's helpers, ported one to one

Legend: `done` = zero diagnostics of lane t6 in the file (check + clippy), fmt applied, its
tests pass; `written, not compiled (wrapped)` = body inside `#[cfg(any())] mod unverified { }`
(coordinator rule 2026-12-02; unwrap = delete the two wrapper lines after the `//!` text and the
last line `} // mod unverified`, then `./x fmt-mine` re-indents); `blocked: <item>` = needs an
item of another lane that does not exist yet.

Probes (expected values of every test that is not a ported test of the original):
`./x js lanes/t6/batch1_probe.ts`, `./x js lanes/t6/batch2_probe.ts`.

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
| attachment_artifacts.rs | skeleton; UNBLOCKED since the end of run 1 (`TurnAttachment` now in agent/turn_state.rs) |
| attachment_placeholder.rs | skeleton; UNBLOCKED (needs attachment_artifacts first) |
| attachment_path_reference.rs | skeleton; UNBLOCKED (needs attachment_artifacts first) |
| tool_result.rs | skeleton; UNBLOCKED (`ToolSchedule` now in tool/scheduler.rs; check `ToolExecutionResult`) |
| steering.rs | skeleton; not blocked (contracts only: MessageInfo, MessagePart, anchors, compact boundary); left for context reasons |
| permission_broker.rs | blocked: contracts `PermissionBrokerPort` has no optional-method probe (REQUESTS.md R-T6-1) |
| attachment_media_resolver.rs | blocked: after attachment_artifacts, attachment_placeholder, attachment_path_reference |
| attachments.rs | blocked: after attachment_media_resolver |
| conversation.rs | blocked: agent/message_history.rs (RuntimeMessageEntry, buildUserMessageEntries, ...), system_reminder/prompt_attachment.rs, `RunModelTextRequestOptions` (types.rs, not ported by t5 yet) |
| media_budget.rs | blocked: conversation.rs (`findLatestRealUserMessageIndex`) |
| media_observability.rs | blocked: media_budget.rs (`MediaBudgetProjection`) |
| provider_entry_origins.rs | blocked: agent/message_history.rs |
| provider_mid_conversation_system.rs | blocked: agent/message_history.rs |
| provider_request_messages.rs | blocked: agent/message_history.rs |
| runtime_provider_request_messages.rs | blocked: agent/message_history.rs, tool/search/exposure.rs, provider_request_messages.rs |
| project_memory.rs | blocked: memory/project_root.rs (`resolveProjectMemoryRoot`) |
| gen_ui_output.rs | blocked: runtime/internal.rs (`AgentRuntimeInternal`, lane t5) |
| permission_grant_resume.rs | blocked: runtime/internal.rs |
| turn_errors.rs | blocked: runtime/internal.rs, errors/error_payload.rs |
| streaming_tool_ledger.rs | blocked: runtime/internal.rs |
| child_client_ports.rs | not checked in run 1 (needs types.rs items, subagent/interaction_origin.rs exists) |
| runtime_tools.rs | blocked: runtime/internal.rs, methods files, project_memory.rs |
| project_memory_agent.rs | blocked: runtime/internal.rs, agent/message_history.rs, runtime_provider_request_messages.rs |
| project_memory_dream.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_extraction.rs | blocked: runtime/internal.rs, memory/*, project_memory_agent.rs |
| project_memory_recall.rs | blocked: runtime/internal.rs, memory/*, agent/message_history.rs |

Totals: 21 of 48 done (73 tests), index.rs partial, 26 skeletons.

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
