# Lane q3: decisions other lanes see (zc-provider, zc-provider-node, zc-contracts)

## Part C, decision 1: the model invocation context is an explicit parameter

TypeScript: `getCurrentModelInvocationContext()` / `runWithModelInvocationContext(ctx, fn)` (an
`AsyncLocalStorage` in contracts/src/model/invocation-context.ts). Its users
(apps/zcode-cli/packages): core `runtime-model.ts` and `model-status-sink.ts` wrap a `Model` and
add their part with `{ ...getCurrentModelInvocationContext(), ...createContext(request) }`;
tool handlers (`websearch.ts`, `webfetch-processing.ts`, `read-session-context.ts`) and
runtime methods (`turn-model`, `sample-model`, `compact-summary-model-request`,
`title-generation-sidecar`, `target-completion-verification`, `workspace-generate-text`) set it
around a model call; the one deep reader is the adapters `runner.ts` (`toLegacyRequest`), which
needs the merged context of every wrapper layer when it builds a request (also for retries inside
a stream).

What callers need is "the context of this model call, with every wrapper layer's additions
merged, inner layers winning", available to the adapter at request time. Lane o4 built a
thread-local stack. That breaks on every thread hop (parallel tool runs, sidecars, a stream
consumed on another thread, `zc_rt::par`), where `AsyncLocalStorage` never loses the context, and
docs/PORTING.md section 5 asks for explicit context. No Rust code used the thread-local API yet.

Decision (implemented): `Model::generate_text(&self, request, invocation: &ModelInvocationContext)`
and `Model::stream_text(&self, request, invocation)`. A wrapper computes
`invocation.merged(&own)` (`ModelInvocationContext::merged` = `{ ...self, ...overlay }`, fields
the overlay leaves unset keep the outer value) and passes it to the model it wraps; a stream
implementation that needs the context while it is consumed keeps its own copy. The thread-local
`get_current_model_invocation_context`, `run_with_model_invocation_context`,
`ModelInvocationContextStream` and `run_stream_with_model_invocation_context` are removed; their
two tests are replaced by a test of the merge semantics (inner wins, outer kept, outer unchanged).

Same pattern still present (not part of this decision, flagged for the owner of the callers):
`tracing/tracer.rs` keeps a thread-local `run_with_context` / `get_current_trace_context`
alongside its explicit `ExecutionContext`.

## Part C, decision 2: name-keyed records keep JavaScript key order

`interfaces::shared::JsRecord<T>` (new, in interfaces/shared.rs): a `Record<string, T>` with
JavaScript key order (canonical array-index keys first in numeric order, then insertion order; an
existing key keeps its place), read and written as a JSON object. API: `new`, `get`, `get_mut`,
`contains_key`, `insert` (returns the old value), `remove`, `keys`, `values`, `iter`,
`iter_mut`, `len`, `is_empty`, `FromIterator`, `IntoIterator`, `Default`, serde.

Replaced every `BTreeMap<String, T>` that is serialized, sent to the model or written to disk:
plugins/index.rs (`PluginOptionValues`, headers, i18n maps, `user_config`,
`enabled_plugins`, `extra_known_marketplaces`, `options`, `mcp_servers`,
`plugin_listings_by_id`, `env`, `PluginUiSurfaceTitle::Localized`), config/index.rs (`servers`,
`skill_overrides`, `command_overrides`, the patch's `servers`, `enabled_plugins`,
`extra_known_marketplaces`, `options`), interfaces/mcp_port.rs (`statuses`, `McpPort::status`).
Records of strings that o5 already held as `serde_json::Map<String, Value>` stay (the Map is
insertion ordered with `preserve_order`). `BTreeSet` of `official_plugins_enabled_by_default` (a
JS `Set`, never serialized as an object) stays. HashMaps used only for lookups inside functions
(workflow/index.rs, rewind/index.rs, in-memory event store) stay.

New tool contracts of this session use `serde_json::Map` (string-valued records such as
`AskUserQuestion.answers`) or `JsRecord` (typed records such as `annotations`).

## zc-provider (all 24 files of `packages/provider`)

- Crate error: `config::schema_validation::ProviderConfigError { Schema, Failed(String),
  Cancelled(CancelReason) }`, `From<SchemaError>`, `From<RtError>`.
- Classes are structs with `pub` fields; `x?: T | null` is `zc_json::Maybe<T>`; `toJSON()` is
  `to_json()` returning the serde struct of the inferred type (TS key order).
- `ConfigOverlay` is a trait (`overlay`, `validate_complete`); helpers `overlay_value`
  (Option), `overlay_maybe` (Maybe), `overlay_config` (nested).
- `ProviderSource<T>`: `read(&self, cancel) -> Result<T, ProviderConfigError>`,
  `on_did_change(Arc<dyn Fn(&str)>) -> Subscription` (`Subscription::unsubscribe()`); the
  snapshot types are shared as `Arc` (`ProviderSource<Arc<ProviderConfigSnapshot>>`, ...).
  `sources::Listeners<E>` is the `Set<listener>` of every observable.
- Services (`AccountProviderService`, `ProviderRegistryService`) run their refresh loop on a
  named `zc_rt::registry` thread; `read`/`refresh`/`start` block on a `Deferred` with the
  caller's cancel token.
- `RegistryProviderConfig` / `RegistryModelConfig` hold the class plus the complete data
  (`complete()`); built only by `create_registry_*_config`.
- `AccountProviderStates` is an insertion-ordered record (visible in account revisions).
- `config::model_config` uses `zc_net::url::Url` (needs the zc-net dependency, REQUESTS.md 1).

## zc-provider-node (all 18 files of `packages/provider-node`)

- Crate error: `provider_config_file_codec::ProviderNodeError { UnsupportedProviderConfigVersion(..),
  Config(ProviderConfigError) }`, convertible both ways at the `zc-provider` trait boundaries.
- File locks and atomic writes are `zc_libs::fsx` (the same lock protocol as
  `@zcode/shared/node`); SHA-256 is `ring` (REQUESTS.md 1).
- `fs.watch` of the Built-in cache and the personal file's `setTimeout` poll are polling threads
  (1 s), stopped by `dispose`.
- Injected I/O (remote release fetch, endpoint resolution, HTTP request of the download) are
  blocking closures taking a cancel token.

## tracer (tracing/tracer.rs): C1 applied, no thread-local

Census of the TS callers of the `AsyncLocalStorage` API (grep over Source_Examples/ZCodium):
3 setters (`runWithContextAsync` in core runtime/methods/turn.ts:238, compact.ts:58,
rewind.ts:49), 10 readers in 6 core files (runtime-tools.ts x3, tools.ts x3, file-rewind.ts x2,
workspace-checkpoints.ts, call-runner.ts), 0 callers of `createSpan`. Every reader is
`options.traceContext ?? getCurrentTraceContext() ?? runtime.rootTraceContext`. Nothing needs a
thread-local, and a thread-local would be wrong: `AsyncLocalStorage` follows the continuation across
`await`, a `thread_local!` stops at every `zc_rt::registry::spawn`, so tool calls on worker
threads would fall back to the root context without notice.

Decision (implemented): `get_current_trace_context`, `run_with_context`, `run_with_context_async`
are removed; `create_span(name, current: Option<&TraceContext>)`. Core passes the turn's trace
context where the TS sets it (turn, compact, rewind) down to where it reads it.

## event reducer (events/event_reducer.rs, event_reducer_helpers.rs)

- `EventReducerPort` (interfaces/session_port.rs) returns `Result<SessionProjection,
  ContractsError>`: the TS throws a `ZodError` from the compact boundary, checkpoint and rewind
  handlers. The other TS handlers cast `e.payload` blindly; a payload that does not decode as its
  interface is `ContractsError::Failed("<event type> payload: ...")` instead of a projection with
  `undefined`/`NaN` fields.
- `EventReducer::new()` stamps the empty projection with the first-use time of the process (the TS
  module load time); `EventReducer::with_initial_time(ms)` takes it explicitly. `reduce` and
  `apply` free functions use `new()`.
- Spread merges (`{...item, ...next}`) run over JSON payloads: a field the payload leaves absent
  keeps its value. A live TS payload with explicit `undefined` keys (for example
  `emitStreamingToolLedgerUpdate` writes `input: options.input` and friends) would clear those
  fields in memory; read back from the event log it behaves as here. Rust has only the second form.
- `positive_integer(&Value) -> Option<f64>` (a JS number).

## workspace hook trust (hooks/workspace_hook_trust.rs)

- `CanonicalWorkspaceHookEntry` / `WorkspaceHookBundleSnapshot` are the structs of
  `zc_shared::workspace_hook_digest` (`CanonicalWorkspaceHookEntryData`,
  `WorkspaceHookBundleSnapshotData`), re-exported; the zod 3 schemas validating them are here.
- `WORKSPACE_HOOK_STATE_ADMISSION_MAP` is `workspace_hook_state_admission(state)`;
  `effectiveRunnable: false | "configured"` is `WorkspaceHookEffectiveRunnable { Never, Configured }`.
- `create_workspace_hook_bundle_snapshot(&Value) -> Result<_, ContractsError>`.

## dynamic workflow run port (interfaces/dynamic_workflow_run_port.rs)

- Synchronous trait with `PortError`, `cancel: &CancelToken` for `signal`, `implements(method)`
  plus `DynamicWorkflowRunOptionalMethod` for the 16 optional methods (lane o4's rule).
- `ok`-discriminated results (`AmendResult`, `ResolveQuestionResult`, `ResumeResult`) are enums
  with serde through a private wire struct; `SubmitResult` is `{ ok: True, run_id }`.
- `DynamicWorkflowRunCancelInitiator { User, Model, Superseded(run_id) }` reads and writes
  `"user"`, `"model"`, `{ "superseded": id }`.
- `maxConcurrency` of submit/amend requests is `f64` (the port floors it itself).
- `bound_dynamic_workflow_run_event_payload` counts string length in UTF-16 units and walks object
  keys in JS enumeration order (array indices first), matching the TS byte for byte on the probe.
- Re-exports the roster, retune, hole and workspace ports and
  `zc_shared::zcode_protocol_v4::workflow_artifact::serialize_workflow_artifact`.
- The workspace port's `error` fields are now `DynamicWorkflowRunError` (were `serde_json::Value`).
