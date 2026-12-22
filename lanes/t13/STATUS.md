# Lane t13 status: the rewind and session fork family of the runtime

## THIRD RUN (2026-12-09)

- Item 1 DONE: the statement gate in `rewind_message::rebuild_conversation_derived_state` is
  gone; it calls `resume::inject_target_state_into_message_history(runtime, target.as_ref())`
  as rewind-message.ts line 707 does. rewind_message.rs has no gate left.
- Item 2 DONE: session_fork.rs is the whole of session-fork.ts, compiling, no gate:
  `resolve_fork_model_selection`, `build_model_selection_entry` (private
  `is_highspeed_provider_id` over `zc_shared::highspeed::HIGHSPEED_PROVIDER_IDS`: the shared
  helper is not ported in zc-shared), `ForkIdentityMap` + `create_fork_identity_map`,
  `collect_fork_goal_snapshots`, `collect_verifier_entry_ids`, `remap_goal_for_fork`,
  `clone_verifier_entry_for_atomic_fork`, `build_atomic_fork_notice`,
  `build_selection_side_chat_boundary`, `commit_atomic_conversation_fork`,
  `create_selection_side_conversation`, `selection_side_chat_history_messages`,
  `fork_stable_conversation_at_message`, `fork_conversation_before_message`,
  `stable_fork_history_messages`. The three entries match the trait signatures of
  internal_turn_methods.rs (options by value, `Result<WorkspaceForkResult, RuntimeError>`).
  Message literals go through JSON into `MessageWithParts` (`message_from_json`).
- Item 3 DONE: file_rewind.rs is the whole of file-rewind.ts (preview, apply with journal and
  compensation, plan). Private SHA-256 (no hash crate) and an ICU-root path order table for
  `localeCompare`, both pinned against node. FOUND in the original: the plan never passes
  `targetTurnId` to `resolveTargetCheckpoints` (file-rewind.ts lines 311 to 315), so a turn
  target alone falls to the latest checkpoint; the port does the same (probe `previewByTurn`).
- Item 4 DONE: probe `lanes/t13/fork_rewind_probe.ts` (run from lanes/t13/scratch). Tests: 2 in
  stable_fork_boundary.rs (constructed runtime + RecordingSessionStore), 3 in session_fork.rs,
  5 in file_rewind.rs (constructed runtime + FS/artifact doubles + in-memory event store).
- R-T13-1 request (coordinator, lane t5 file): add to `RewindConversationToMessageOptions`
  in crates/zc-core/src/runtime/internal_turn_methods.rs (struct at line 185):
  `pub scope: Option<RewindScope>,` and, in the same step, in
  crates/zc-core/src/runtime/methods/rewind_message.rs: the three literals at lines 553, 567
  and 653 gain `scope: Some(scope),` and drop the trailing `Some(scope)` argument; the
  destructuring at line 694 gains `scope,`, and the third parameter `scope:
  Option<RewindScope>` of `rewind_conversation_to_message` (line 692) goes.

## SECOND RUN (BRIEF-2, 2026-12-09)

- Item 1: `./x mine` 0 diagnostics in t13 files, clippy-mine 0; lib-test build blocked by other
  lanes' test code (runtime_command_queue.rs, target_continuation_loop.rs, tool/search/exposure.rs).
- Item 2 DONE: `rewind_message::{rewind_to_message, rewind_cascade_to_message,
  rewind_conversation_to_message}` compile (module `conversation`, glob re-exported). The
  `Message` / `CascadeMessage` gate in `rewind_command_response` and its text
  "rewindToMessage is not compiled yet" are GONE. One statement gate left in
  `rebuild_conversation_derived_state`: `inject_target_state_into_message_history` WAITS ON
  lane t5 (R-T13-3). `hydrateReadFileStateFromSession` = active messages (compact-preserved
  segment excluded) -> completed tool parts of assistant messages -> `deps::
  hydrate_read_file_state_from_session`. Whole build 0 errors, polybius 0, clippy-mine 0.
- Item 3 DONE: `workspace_checkpoints.rs` WHOLE (357 TS lines) compiles:
  `copy_session_messages_for_fork(runtime, CopySessionMessagesForForkOptions) ->
  Result<CopiedSessionMessages>`, `list_workspace_checkpoints(runtime, limit: Option<i64>)`,
  `fork_workspace_from_checkpoint(runtime, Option<ForkWorkspaceFromCheckpointOptions>) ->
  Result<WorkspaceForkResult>`, `load_checkpoint_message_previews(runtime) ->
  Result<HashMap<MessageId, String>>`. `workspace_fork::on_runtime::fork_workspace_at_message(
  runtime, abort: Option<&CancelToken>, forked_session_id: Option<SessionId>, &MessageId,
  &TraceContext)` compiles. The `Fork` gate in `rewind_command_response` and its text
  "forkWorkspaceFromCheckpoint is not compiled yet" are GONE: rewind.rs has no gate left.
- session_fork.rs PARTIAL (compiles, not wrapped): stableForkError, buildForkedSessionInput,
  createForkedSession, forkConversationFromMessage, conversationHistoryBeforeInput,
  copyGoalStateForFork + verifier copies, deriveForkedGoalStatusFromCopiedVerifications,
  forkSourceMessagesForSession, activeForkTranscriptMessages, resolveForkHistoryEndIndex,
  buildForkHistoryMessages, plus `persist_fork_boundary` (shared timeline part + notice of the
  three legacy fork paths). NOT WRITTEN (next run): original lines 68-135 (model selection),
  137-156 + 187-861 (identity map, atomic fork, side chat), 1061-1118 + 1143-1188 (stable fork).
- NOT DONE: file_rewind.rs (717 lines), the stable fork boundary runtime test (item 5).
- Last `ZC_LANE=t13 ./x test -p zc-core --lib runtime::`: 267 passed, 0 failed, 483 filtered.

## COMPILE NOW (free functions, `runtime: &AgentRuntime` first, ruling R-T5-15)

- `crate::runtime::methods::rewind::execute_rewind_command(runtime: &AgentRuntime, input: &str, command: &ParsedRewindCommand, turn_id: &TurnId, turn_trace_context: &TraceContext, abort_signal: Option<&CancelToken>, input_id: Option<&str>) -> Result<TurnResult, RuntimeError>` (signature = the trait's in internal_turn_methods.rs)
- `crate::runtime::methods::stable_fork_boundary::persist_stable_fork_completion_boundary(runtime: &AgentRuntime, input: PersistStableForkCompletionBoundaryInput { boundary_message_id: MessageId, start_message_id: MessageId, history_round_count: i64, trace_context: TraceContext }) -> Result<(), RuntimeError>` (matches turn.rs's call)
- `crate::runtime::methods::rewind::format_rewind_status(runtime) -> Result<String, RuntimeError>`
- `crate::runtime::methods::rewind::rewind_workspace_to_checkpoint(runtime, RewindWorkspaceToCheckpointOptions<'_>) -> Result<WorkspaceRewindResult, RuntimeError>`
- `crate::runtime::methods::rewind::finish_unavailable_rewind(runtime, FinishUnavailableRewindOptions<'_>) -> Result<WorkspaceRewindResult, RuntimeError>`
- `crate::runtime::methods::workspace_checkpoints::restore_workspace_checkpoint_artifact(runtime, &WorkspaceCheckpointArtifact, &TraceContext, Option<&CancelToken>) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError>`
- `crate::runtime::methods::workspace_fork::on_runtime::{restore_workspace_checkpoint_files(runtime, &[WorkspaceCheckpointFile], &TraceContext, Option<&CancelToken>) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError>, file_system_error(FileSystemPortError) -> RuntimeError}`
- `crate::runtime::helpers::rewind::rewind_on_runtime::*`: every helper of the original's helpers/rewind.ts over session events and store messages (select_checkpoint_for_rewind / _for_message / s_for_messages / _for_messages, active_suffix_message_ids_for_rewind, preview_text_from_message, build_message_rewind_evaluation_items, build_rewind_evaluation_items, the five notice bodies, format_unavailable_rewind_response with all reasons, contracts_error).

### Statement gates (ruling R-T10-12), all inside `rewind::rewind_command_response`

- `ParsedRewindCommand::Fork` arm: WAITS ON `methods::workspace_checkpoints::fork_workspace_from_checkpoint` (lane t13, next). While absent: the turn fails with `Error: forkWorkspaceFromCheckpoint is not compiled yet` through the original's "Rewind failed" path.
- `ParsedRewindCommand::Message` / `CascadeMessage` arms: WAITS ON `methods::rewind_message::{rewind_to_message, rewind_cascade_to_message}` (lane t13, next). While absent: the turn fails with `Error: rewindToMessage is not compiled yet`.
- Status and Apply (`/rewind`, `/rewind latest`, `/rewind <checkpoint>`) run the original's code whole.

## Files

| file | state |
|---|---|
| methods/rewind.rs | done except the two statement gates above (zc-core whole build 0 errors 0 warnings, clippy-mine 0) |
| methods/stable_fork_boundary.rs | done (compiles, clippy 0); test not written yet |
| helpers/rewind.rs | screen code unchanged; `rewind_on_runtime` added, compiles |
| methods/workspace_fork.rs | screen code unchanged; `on_runtime::restore_workspace_checkpoint_files` added; `forkWorkspaceAtMessage` not written yet |
| methods/workspace_checkpoints.rs | `restore_workspace_checkpoint_artifact` compiles; rest not written |
| methods/session_fork.rs | not written |
| methods/rewind_message.rs | written whole (740 TS lines). COMPILE: `rewind_workspace_to_message(runtime, RewindToMessageOptions<'_>) -> Result<WorkspaceRewindResult, RuntimeError>`, `rewind_workspace_cascade_to_message` (same signature), `is_rewindable_user_prompt(&MessageWithParts) -> bool`, private `read_active_messages_for_workspace_rewind`, `rewind_workspace_to_checkpoints`, `read_workspace_checkpoint_artifact`. WRAPPED (`mod unverified`, written, not compiled): `rewind_to_message`, `rewind_cascade_to_message`, `rewind_conversation_to_message` and the conversation plan; WAITS ON a Rust `hydrate_read_file_state_from_session` (none exists), a free `inject_target_state_into_message_history` (trait only), `turn_model_step_usage::main_turn_cache_hit_aggregate_from_messages` (gated), and name checks of `hydrate_message_history_from_session`, `ConversationRewindKind`, `RuntimeBackgroundStopOptions`, `RuntimeTaskSnapshot` fields |
| methods/file_rewind.rs | not written |
| methods/workspace_checkpoint_persistence.rs | untouched |

## Verification state at stop (first run)

- zc-core whole build 0 errors 0 warnings and clippy-mine 0 were measured with rewind.rs,
  stable_fork_boundary.rs, helpers/rewind.rs `rewind_on_runtime`, workspace_fork.rs
  `on_runtime` and workspace_checkpoints.rs in place (before rewind_message.rs and before the
  helper tests were added).
- After that: rewind_message.rs (compiled half) and the three tests in
  `helpers::rewind::rewind_on_runtime::tests` (expected values from
  `lanes/t13/rewind_helpers_probe.ts`, run 2026-12-08) pass type check (`./x mine`: no
  diagnostics in lane t13's files) but borrow check, lints and the tests did NOT run: the lib
  and lib-test builds stop at lane t5's compact_active.rs (8 to 14 errors, mid-unwrap, retried
  3 times). FIRST STEP of the next run: `./x mine -p zc-core`, `./x clippy-mine -p zc-core`,
  `./x test -p zc-core --lib runtime::` and `./x mine -p polybius`.
- Not written: tests of the functions over the runtime (`execute_rewind_command`,
  `persist_stable_fork_completion_boundary`, the rewind_message workspace half), to be written
  in `#[cfg(any())]` with WAITS ON: AgentRuntime::new.
- Order changed: rewind-message.ts was written before session-fork.ts because it removes the
  statement gates of `execute_rewind_command` and does not import session-fork.ts.

## Where one to one could not be kept

- helpers/rewind.rs: the inner module is `rewind_on_runtime`, not `on_runtime` (`helpers/index.rs` glob-re-exports this file beside `helpers/compact.rs`, which has an `on_runtime`; two such globs are the hard error `ambiguous_glob_reexports`).
- workspace_fork.rs: the runtime restore does not share the screen's core: the screen's restore writes through `std::fs` with the D9.3 check, the original's goes through the `FileSystemPort` without it.
- `buildMessageRewindEvaluationItems`: the store's compaction part already holds the typed `CompactBoundaryPayload`, so `parseCompactBoundaryPayload` is not re-run on it.
- `previewTextFromMessage`: JS `\s` collapsed with `char::is_whitespace` (differs only for U+FEFF).
- stable_fork_boundary.rs: `typeof store.readTarget === "function"` has no Rust form (`read_target` is a required port method); `store.sessionEntries` is tested with `implements(SessionEntries)`. The anchor is the Rust struct, so its JSON key order is the struct's, not the spread order of the original.
- rewind_message.rs: `rewindWorkspaceCascadeToMessage` and `isRewindableUserPrompt` are `pub` (private in the original) while their callers stay wrapped (dead-code rule); `rewind_conversation_to_message` takes `scope` as a third parameter until R-T13-1.
- rewind.rs / rewind_message.rs: `crypto.randomUUID()` is `zc_libs::ids::uuid_v4()`; `JSON.parse` failure is a `SyntaxError` with serde_json's message (only logged).
