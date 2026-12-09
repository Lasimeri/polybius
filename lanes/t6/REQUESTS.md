# Lane t6 requests (files lane t6 does not own)

## R-T6-4 (owner of `crates/zc-core/src/tool/search/exposure.rs`, listed for lanes t1 and t8): `buildToolExposure`

`runtime/helpers/runtime_provider_request_messages.rs` keeps `prepare_runtime_provider_request`
gated in place on it (and through it `project_memory_agent.rs`'s request preparation).
exposure.rs is still a one-line skeleton (2026-12-07), although lane t6's third brief listed it
as compiling. Needed, one to one from `tool/search/exposure.ts`: `build_tool_exposure(input)`
with the input `{ model, mode, tools, registry, entries }` and the result `{ entries, tools,
loadedToolCallIds (a BTreeSet<String>), context (with `mode`), reason }`.

## R-T6-1 (owner of `crates/zc-contracts/src/interfaces/permission_port.rs`): the optional methods of `PermissionBrokerPort`

`runtime/helpers/permission-broker.ts` tests a broker for two optional methods at run time
(`typeof broker.resolvePermission === "function"`, `typeof broker.listPendingRequests ===
"function"`). The Rust `PermissionBrokerPort` has only `request_permission` and no way to ask
for more, so `is_resolvable_permission_broker` / `is_inspectable_permission_broker` cannot be
written one to one. Please give it the optional-method form the other ports already use
(`ToolArtifactStorePort`, `SessionStorePort`):

- `pub enum PermissionBrokerOptionalMethod { ResolvePermission, ListPendingRequests }`
- `fn implements(&self, method: PermissionBrokerOptionalMethod) -> bool { false }`
- `fn resolve_permission(&self, request_id_or_tool_call_id: &str, result: &PermissionBrokerResult) -> bool`
  with a default body (unsupported: `false`)
- `fn list_pending_requests(&self) -> Vec<PermissionBrokerRequest>` with a default body (empty)

Then the two helpers are `broker.implements(..)`, and lane t4's `methods/config.rs` host trait
method `list_pending_requests() -> Option<Vec<_>>` can call the port directly.

(Delivered by lane t8, part 4.)

## R-T6-3 (lane t5, `crates/zc-core/src/runtime/types.rs`; and `zc_rt::CancelReason`): carriers for `helpers/turn-errors.ts`

turn-errors.ts cannot be ported one to one on today's `RuntimeError`:
1. `createExternalTurnFaultError(code, message)` returns an `Error` with own properties
   `code` and `zcodeTurnFault: "zcode.externalTurnFault"`; `findExternalTurnFault` walks the
   `cause` chain (depth 0..=6) for that marker. `ThrownError { name, message, code, core,
   cause }` has no place for the marker. Asked: a field `turn_fault: bool` on `ThrownError`
   (false in every existing constructor), or an equivalent the owner prefers.
2. The host aborts a turn with the fault error as `AbortSignal.reason`
   (`findExternalTurnFault(abortSignal?.reason)`), and `createTurnAbortScope` forwards the
   parent's reason. `CancelReason` is `User | Timeout | Shutdown | Superseded | Other(String)`:
   it cannot carry an error. Asked: a way to read the fault from a cancelled token (for example
   `CancelReason::Fault { code, message }`), or a ruling that the fault travels only as the
   thrown error.
3. `projectExecutionErrorPayload(coreError, ...)` and `isModelContextExceededError(error)` take
   the thrown value as `&Value`: a `RuntimeError` -> JSON projection (`name`, `message`,
   `code`, `type`, `context`, `cause`, ...) is needed; if no lane owns one, lane t6 writes it as a
   private helper in turn_errors.rs.
Until then turn_errors.rs stays a skeleton (the turn loop's callers are not written either).

## R-T6-2 (owner of `crates/zc-core/src/memory/extraction.rs`, lanes t1/t3): the Extraction scheduler

`runtime/internal.rs` (lane t5) names `ProjectMemoryExtractionScheduler`, which the original
defines in project-memory-extraction.ts as
`MemoryExtractionScheduler<ProjectMemoryExtractionSnapshot>` (memory/extraction.ts). Lane t6
cannot write that type without a stand-in. Needed from memory/extraction.rs, one to one:
`MemoryExtractionSnapshot { boundary_message_id, durable_messages }`, the generic
`MemoryExtractionScheduler<T>` (`drain`, `get_cursor`, `has_pending_work`, `schedule`,
`shutdown`; a cloneable handle, since the runtime and the scheduled task share it),
`MemoryExtractionExecutionStatus { Success, Aborted, Error }`,
`create_memory_extraction_scheduler(execute)`, `build_memory_extraction_prompt({ manifest,
message_count })`. Also `memory/memory_agent_loop.rs` `run_memory_agent_loop` and
`memory/dream.rs` (lock, timing, prompt, touched paths) for the gated Dream and Extraction
bodies.
