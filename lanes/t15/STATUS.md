# Lane t15: the model adapter (`crates/zc-adapters/src/model/`)

Original (read-only): `Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/model/` (62 files).

## Public surface for lane t17 (crates/zc-bootstrap)

- `zc_adapters::model::runner::AiSdkModelAdapter`
  - `pub fn new(options: AiSdkModelAdapterOptions) -> AiSdkModelAdapter`
  - `pub fn create_model(&self, options: CreateAiSdkModelOptions)
    -> Result<Box<dyn zc_contracts::model::model::Model>, CreateAiSdkModelError>`
  - `pub fn add_status_sink(&self, sink: Arc<dyn ModelStatusSink>)`,
    `pub fn set_model_io_full_retention_enabled(&self, enabled: bool)`
  - `AiSdkModelAdapterOptions` (all `Option`, `Default`): default_headers,
    request_security_state, endpoint_routing_port, network, runtime, env (BTreeMap), debug_dir,
    logger, retry (`AiSdkModelRetryOptions`), status_sink, stream_idle_timeout_ms,
    model_io_full_retention_enabled, clock (`Arc<dyn zc_rt::Clock>`, `None` = system clock).
  - `CreateAiSdkModelOptions { provider_id: String, model_id: String, provider_config:
    RegistryProviderConfig, model_config: RegistryModelConfig, display_name: Option<String>,
    options: Option<ModelOptions>, request_dependencies: Option<ModelRequestDependencies> }`
- `zc_adapters::model::model::create_model(input: CreateModelOptions)
  -> Result<Box<dyn Model>, ModelProtocolError>` (unchanged from run 1).
- The executor: `zc_adapters::model::runner::AiSdkModelExecutor` (implements
  `model::ModelExecutor`; built only by `AiSdkModelAdapter::create_model`).
- The stream: `zc_adapters::model::runner_stream::run_stream_text(input: RunStreamTextInput)
  -> RunStreamText`; `RunStreamText::next(&mut self, cancel: &CancelToken)
  -> Result<Option<ModelStreamEvent>, Box<AiSdkModelAdapterError>>`. Through the contracts
  `ModelEventStream` the error is `ModelProtocolError { code, message, context }`
  (`runner::to_protocol_error`).

## Run 5 outcome (measured)

All 62 files of the folder now have their Rust file written (58 ported, 4 account one-liners);
`request-observations.ts` still has no Rust file (no ledger row). Gates removed: the one in
runner.rs (`generate_text`) and the three in runner_stream.rs (`should_record_model_io`, both
`record_stream_text_debug` calls). Gates left: the two zc-aisdk provider factories in
model_execution.rs (unchanged, see WAITS ON).

Proofs (every probe: Bun.serve on 127.0.0.1 port 0, HOME=lanes/t15/scratch, key
`probe-dummy-key`, retry maxAttempts 2 without delay; every Rust test: `zc_net` server on
127.0.0.1:0, joined, 120 s deadline):

| probe | Rust test (`model::...`) | cases | result |
|---|---|---|---|
| `generate_probe.ts` | `runner::tests::generate_text_runs_against_a_scripted_server_like_the_original` | text, tool call, usage, HTTP 500 (2 requests), malformed JSON body | 15 of 15 lines equal at the first run |
| `model_io_probe.ts` | `runner::tests::model_io_records_equal_the_original` | generate text (production), stream text (development), generate HTTP 500 (two error records, the second a message delta) | 11 of 11 lines equal (request id, times, response headers, `x-request-id` / `x-zcode-trace-id` values and the error stack fixed on both sides); the key and the `authorization` header are absent from the records |
| `stream_probe2.ts` | `runner::tests::more_stream_cases_equal_the_original` | SSE business error after a text frame in one chunk, two tool calls, tool arguments in 4 pieces, HTTP 429 with `retry-after: 0` (2 requests), HTTP 400 (1 request), first chunk an error object | 41 of 41 lines equal after the fix below |
| `claims_probe.ts` | tool_transform, model_option_map_fetch, system_message_compat tests | see the claims below | equal after the fixes below |

Claims of earlier runs, checked:
- (a) model_execution SSE business-error transform: the claim "frames before the failing frame
  of the same chunk are delivered before the error" was WRONG. The original drops them
  (`controller.error` resets the queue): it yields no event, retries, and ends with
  `model_rate_limited` attempt 2 of 2. Measured first difference before the fix: line 1, Rust
  `EVENT {"type":"start"}` against the original's `ERROR ...`. Fixed: the unread frames of the
  chunk are dropped with the error (`ProviderBusinessErrorSseBody::emit_frame`).
- (b) tool_transform native web search: id `anthropic.web_search_20260209` and args
  `{"maxUses":3,"allowedDomains":["a.example"]}` were right; the input schema `{}` was WRONG:
  the SDK factory's schema is `{"$schema":"http://json-schema.org/draft-07/schema#",
  "type":"object","properties":{"query":{"type":"string"}},"required":["query"],
  "additionalProperties":false}`. Fixed and pinned.
- (c) model_option_map_fetch: a JSON parse failure is now the record `{name: "SyntaxError",
  message}` with JavaScriptCore's text, reproduced for the probed inputs `{`, `""`, `{"a":`,
  `[1`, `nul`, `{"a" 1}` (messages `Expected '}'`, `Unexpected EOF` twice, `Expected ']'`,
  `Unexpected identifier "nul"`, `Expected ':' before value in object property definition`);
  `[]` and `1` give `Error` "Model option maps require a JSON object request body." (were
  already equal). Other parse failures keep serde's message (not pinned). The non-text body
  error ("Model option maps require a JSON text request body.") still has no Rust form: a
  `FetchRequest` body is `Option<String>`, so no non-text body can reach the wrapper.
- (d) system_message_compat: pinned by a probe (2 cases, equal). request_security.rs holds only
  interfaces (no behaviour); its traits are exercised by the test of
  request_security_edition/index.rs. model_option_map_fetch: see (c).

Tests this run: runner (4 end-to-end), runner_debug (1), runner_debug_redaction (1),
openai_responses_json_compat (1), anthropic_stream_compat (2), tool_transform (+1),
model_option_map_fetch (1), system_message_compat (1).

## Run 4 outcome (measured)

`ExecutableModel::stream_text` RUNS through the real executor against a scripted server on
127.0.0.1: test `model::runner::tests::stream_text_runs_against_a_scripted_server_like_the_original`
(server = `zc_net::server::Server` on 127.0.0.1:0, joined; whole run under a 120 s deadline).
Probe of the original: `lanes/t15/stream_probe.ts` (`HOME=lanes/t15/scratch ./x js
lanes/t15/stream_probe.ts`; Bun.serve on 127.0.0.1 port 0; adapter `env: {}`, retry
`maxAttempts 2, baseDelayMs 0, maxDelayMs 0, jitter false`). The test embeds the probe's
printed lines (CASE / EVENT / END or ERROR / HITS) and compares line for line: 51 of 51 equal.

| case | result |
|---|---|
| text (two deltas, finish stop) | equal: start, text_start, 2 text_delta, text_end, finish; 1 request |
| tool call (two argument deltas, finish tool_calls) | equal: start, tool_input_start, 2 tool_input_delta, tool_input_end, tool_call {city: Paris}, finish tool-calls; 1 request |
| reasoning part (reasoning_content then content) | equal: reasoning_start/delta/end, then the text events, finish; 1 request |
| finish with usage (usage chunk after finish) | equal: finish usage {inputTokens 3, outputTokens 2, totalTokens 5, cacheReadTokens 0, reasoningTokens 0}; 1 request |
| HTTP 500 with a JSON body | equal: no event; error model_request_failed "Provider returned a server error.", reason server_error, retryable true, statusCode 500, source provider, errorPhase stream, attempt 2 of 2; 2 requests |
| stream cut mid-answer (no finish chunk, no [DONE]) | equal: text events, finish "other" without providerMetadata; 1 request |

No first difference was found, so no port fix was needed. The case "cut" is a body that ends
cleanly before any finish chunk (not a dropped TCP connection: Bun.serve has no portable way to
reset mid-body, so both sides serve the same complete-but-truncated body).

Unit tests this run: runner_diagnostics (3), runner_stream (2), runner (1, the end-to-end one).

NEXT (step 5, in this order): `runner_debug.rs` (905 lines) with `runner_debug_redaction.rs`
(78), then remove the three `#[cfg(any())]` gates in runner_stream.rs; `runner_generate.rs`
(689) and remove the gate in runner.rs `AiSdkModelExecutor::generate_text`; then
`anthropic_stream_compat.rs`, `openai_responses_json_compat.rs`,
`provider_endpoint_routing_options.rs`, `endpoint_routing_edition/index.rs`, `index.rs`.

## Run 3 outcome (measured)

The stream path still does NOT run: `runner-stream` (1,718 lines) and `runner` (408) are not
written, so no probe was run and `ExecutableModel::stream_text` has not reached a server.
Run 3 wrote 20 files on the path (model-execution whole, then the runner layers below
runner-stream); all compile with 0 diagnostics in lane files; `./x test -p zc-adapters --lib
model::` passed 35 of 35 at the last checkpoint (see the end of this file for the final run).

NEXT (in this order, nothing before it): `runner-diagnostics.ts` (542), `runner-debug.ts` (905; runner-stream needs
`isDevelopmentModelIOEnv`, `recordStreamTextDebug`, `shouldRecordModelIO`), then
`runner-stream.ts` from `runStreamText` (line 98; read through line 440 in run 3), then
`runner.ts` (`AiSdkModelAdapter::create_model` builds the `ModelExecutor`), then the probe
`lanes/t15/stream_probe.ts` (six cases, see Probes).

Method deviation (stated): run 3 wrote each file whole and compiled it, without the
`#[cfg(any())] mod unverified` wrapper step; every file compiled at its first or second build.

## Error model (binding for the rest of the folder)

A thrown value is its JSON record: `zc_aisdk::error::AiError::to_json()` for SDK errors,
`model_execution::thrown_error_record(&AiError)` for any error that crossed the SDK (it keeps the
fields of `ProviderBusinessError` and of `ThrownErrorRecord`, the adapter's record-only errors
such as the TLS validation error). `failure_inspection` reads records: `APICallError.isInstance`
is `name == "AI_APICallError"`. `failure_classifier::provider_business_error_from_record`
rebuilds the struct from its record. The idle timeout is the record of
`ModelStreamIdleTimeoutError` (`code` `MODEL_STREAM_IDLE_TIMEOUT`), read by
`failure_classifier::is_model_stream_idle_timeout_record`.

## Import order (measured with grep over the folder; `<-` lists local imports)

Leaves (no local import): anthropic-reasoning-metadata, anthropic-stream-compat, errors,
failure-inspection, failure-tls, media-transform-policy, model-option-map-fetch,
model-request-headers, model, official-coding-plan-gateway, off-peak-request-auth,
openai-responses-json-compat, opencode-session, provider-endpoint-routing-fetch,
provider-endpoint-routing-options, request-admission, request-observations, request-security,
retry-policy, runner-network-headers, runner-record, stream-idle-timeout, stream-retry-boundary,
strict-tool-schema, system-message-compat, tool-input-normalization, tool-search.

Layer 2: tool-call-validation <- errors; retry-budget <- retry-policy; runner-debug-redaction <-
runner-network-headers; tool-result-media-projection <- media-transform-policy; tool-transform <-
errors strict-tool-schema; reasoning-history-normalization <- failure-inspection;
failure-provider-business-codes <- failure-inspection model-execution; model-execution <-
anthropic-stream-compat failure-tls model-option-map-fetch model-request-headers
openai-responses-json-compat provider-endpoint-routing-fetch request-security
request-security-edition/index.

Layer 3: streaming-tool-call-assembler, transform, runner-runtime <- model-execution,
failure-ai-sdk-provider-error, anthropic-request-metadata <- model-execution runner-status.

Layer 4: runner-runtime-headers, runner-normalization, failure-classifier,
provider-finish-business-error, account-request-retry (account only), runner-attribution and
runner-status (import each other).

Layer 5: runner-telemetry, workflow-model-failure-policy, empty-completion-retry, runner-retry,
runner-options, runner-diagnostics, runner-debug. Layer 6: runner-stream (27 imports),
runner-generate (23). Roots: runner, index.

## File states

done (compiled, 0 diagnostics, unit tests pass):
- run 1: model.rs (2 tests), errors.rs (1), runner_record.rs (1), stream_retry_boundary.rs (1),
  tool_search.rs (1), tool_input_normalization.rs (1), stream_idle_timeout.rs (2),
  strict_tool_schema.rs (2), system_message_compat.rs (0), retry_policy.rs (1),
  retry_budget.rs (1), tool_call_validation.rs (1), media_transform_policy.rs (1)
- run 2: tool_transform.rs (2), anthropic_reasoning_metadata.rs (1),
  tool_result_media_projection.rs (1), transform.rs (1), streaming_tool_call_assembler.rs (1),
  failure_inspection.rs (1), reasoning_history_normalization.rs (1), model_request_headers.rs
  (1), failure_tls.rs (1), opencode_session.rs (1), request_security.rs (0),
  request_security_edition/index.rs (1), model_option_map_fetch.rs (0)
- run 3: model_execution.rs (2 tests), provider_endpoint_routing_fetch.rs (0),
  runner_runtime.rs (0), runner_runtime_headers.rs (0), runner_network_headers.rs (1),
  runner_normalization.rs (0), runner_attribution.rs (1), runner_status.rs (0),
  runner_options.rs (0), request_admission.rs (0), request_security_edition/recovery.rs (0),
  anthropic_request_metadata.rs (1), failure_provider_business_codes.rs (1),
  failure_ai_sdk_provider_error.rs (1), failure_classifier.rs (1), runner_telemetry.rs (0),
  runner_retry.rs (1), empty_completion_retry.rs (0), provider_finish_business_error.rs (1),
  workflow_model_failure_policy.rs (1)

compile-only (no test of its own yet): every run-3 file marked (0) above; the stream probe will
cover model_execution, runner_options, runner_normalization and runner_status end to end.

not ported (docs/PORTING.md section 7, one-line files with the comment):
official_coding_plan_gateway.rs, off_peak_request_auth.rs, offpeak_retry.rs,
account_request_retry.rs.

no Rust file in the ledger: `request-observations.ts` (see run 2; not needed yet: the
pass-through security edition records no observation).

- run 4: runner_diagnostics.rs (3 tests), runner_stream.rs (2 + covered end to end),
  runner.rs (1 end-to-end test against the probe of the original); each with gates (below).

- run 5: runner_generate.rs (end to end), runner_debug.rs (1 + end to end),
  runner_debug_redaction.rs (1 + end to end), anthropic_stream_compat.rs (2),
  openai_responses_json_compat.rs (1), provider_endpoint_routing_options.rs (types only),
  endpoint_routing_edition/index.rs (0), index.rs (barrel). The anthropic and openai compat
  wrappers are called only from the gated zc-aisdk factory arms (their unit tests run).

Totals after run 5: 62 files written (58 ported, 4 account one-liners), 0 not written,
`request-observations.ts` without a Rust file.

## Deviations from one to one

- model.rs `bind`: the contracts trait returns `Box<dyn Model>`, not a Result; an invalid
  binding keeps the merged options and the request-time `validate_options` rejects them.
- model.rs: `ModelExecutor` methods take the `ModelInvocationContext` explicitly.
- stream_idle_timeout.rs: the read is a closure over a cancel token; the timeout is
  `CancelReason::Fault { code: "MODEL_STREAM_IDLE_TIMEOUT" }`.
- tool_input_normalization.rs, tool_search.rs, model_request_headers.rs, failure_inspection.rs,
  tool_transform.rs, transform.rs, streaming_tool_call_assembler.rs,
  reasoning_history_normalization.rs, model_option_map_fetch.rs: as recorded in run 2 (header
  records are ordered `Vec<(String, String)>`, results instead of throws, `f64` status codes).
- model_execution.rs: the language model factory is applied at once (the TypeScript always
  calls it immediately); `bind_model` returns a Result (option map compile failure, missing
  access); the network fetch is bridged to the SDK `Fetch` like `zc_aisdk::fetch::NetFetch`; a
  TLS failure of the network layer is the record of Node's `TypeError("fetch failed")` with the
  TLS `cause.code`; `response.clone()` is a read of the first bytes replayed before the rest
  (`PrefixedBody`); in the SSE business-error transform the unread frames of the failing chunk
  are dropped with the error, as WHATWG `controller.error` does (run 5, pinned by
  `stream_probe2.ts`); `withoutRequestVerificationHeaders` is not called (it
  removes nothing in this edition; its Rust signature takes a `Map`, the headers are an ordered
  list); `createProviderBusinessErrorFetch` with both a `fetch` and proxy settings uses the
  given fetch (the only call site passes no proxy settings).
- runner_runtime.rs: `AiSdkModelRuntime` is a trait over the `zc_aisdk` functions;
  `ResolvedAiSdkModel` derefs to `AiSdkResolvedModel`; `AiSdkModelTextRequest` holds the
  contracts `ModelTextRequest`.
- runner_normalization.rs: the SDK structs always have tool call ids and names, so the
  `randomUUID` / `"unknown"` fallbacks have nothing to read; a tool error's absent output is
  `null` in `ModelToolResult.output`; a `finish` part carries only `rawFinishReason` into
  `providerMetadata` (the SDK's `finish` part has no providerMetadata or response).
- runner_status.rs: contracts status sinks cannot fail, so the "sink failed" warnings have no
  branch; the queued / admitted publishers are functions.
- runner_retry.rs: `Math.random()` is a parameter (`random_unit()` gives one);
  `instanceof AiSdkModelAdapterError` is an `existing` parameter.
- failure_classifier.rs: records instead of objects (see Error model).
- empty_completion_retry.rs: the backoff takes the clock; the jitter takes `random_unit()`.
- provider_finish_business_error.rs: the visited set is node addresses inside one JSON tree.
- workflow_model_failure_policy.rs: `Date.now()` is a parameter; an unknown code or reason
  string read from a record matches no row (policy retry).

- runner_diagnostics.rs (run 4): a chunk is the SDK `TextStreamPart`, read as its JSON
  (`to_json`); a finish chunk's usage comes from the typed part; undefined keys are left out of
  the log records; `toLogError` builds a `LogError` from the record's message.
- runner_stream.rs (run 4): the async generator is a registry thread with a demand handshake
  (it runs only as far as the consumer pulled; dropping the stream is `return()`); the
  generator's error is `Box<AiSdkModelAdapterError>`; `Date.now()` is the input's `clock`
  (a new input field) and `Math.random()` is `random_unit()`; `closeStreamIteratorBestEffort`
  drops the SDK stream (not awaited) or drains `consume_stream` on a thread for at most 1 s
  (awaited); the attempt abort reason is `CancelReason::Other("Model stream attempt ended
  before natural EOF.")`; the consumer's own `cancel` ending a wait gives a
  `model_request_cancelled` adapter error (the JavaScript `next()` has no cancel argument).
- runner.rs (run 4): the executor is the type `AiSdkModelExecutor`; the adapter takes a
  `clock`; `create_model` returns its binding error (`CreateAiSdkModelError`) instead of
  throwing; `addStatusSink`'s combined sink calls both sinks in order (a Rust sink cannot fail);
  the stream's error crosses `ModelEventStream` as `ModelProtocolError` with the adapter
  error's code, message and context (its cause and usage do not cross: the contracts error has
  no such fields); `requireMaxOutputTokens` cannot fail (the resolved options are required).

- runner_generate.rs (run 5): the blocking SDK call runs on a registry thread and the runner
  waits for it or the request's cancel token (`waitForGenerateTextOrAbort`); a cancel is the
  SDK's cancelled error carrying the cancel reason (the original rejects with `signal.reason`
  or `Error("Model request was cancelled.")`).
- runner_debug.rs (run 5): the record is written only under the caller's `debugDir`; the
  original's fallback `~/.zcodium/cli/{debug,rollout}` is not ported (without a directory
  nothing is written). `serializeError` has no `stack`. The fallback request body leaves
  `tools` out (JavaScript tool objects with schema getters). The failed-stream aggregate does
  not wait 1 s: the SDK stream's settled outcome is known when the stream ended.
- anthropic_stream_compat.rs, openai_responses_json_compat.rs (run 5): `response.clone().text()`
  is a full read; an unchanged response goes on with the bytes read.
- index.rs (run 5): `EnvRecord` is re-exported explicitly from model_execution (retry_policy's
  is private in the original).

## Account features not ported (docs/PORTING.md section 7)

- endpoint-routing-edition/index.ts (run 5): the port never reroutes (`{ routed: false, url }`
  for every URL), as official-coding-plan-gateway.ts is not ported.
- provider-endpoint-routing-options.ts (run 5): `readZCodeJwt` (the vendor login token) is not
  carried.

- official-coding-plan-gateway.ts: no reroute; requests go to the configured base URL.
- off-peak-request-auth.ts: no refresh; the configured headers and key are sent.
- offpeak-retry.ts: no off-peak queue wait; the ordinary retry policy applies.
- account-request-retry.ts: no project-token refresh; the ordinary failure classification.
- model-execution `applyModelRequestAuth`: no zhipu-account stripping of static auth headers;
  `apiKeyId` never reaches the endpoint routing fetch (the request goes on with the configured
  headers and key, overlaid by a request auth when given).
- runner-runtime / runner-runtime-headers: `accountAccess` and
  `refreshRuntimeHeadersBeforeAttempt` do not exist; every attempt uses the bound model.
- runner-options `shouldIncludeStreamResponseBody` (start-plan mode): always false.
- runner.ts (run 4): `refreshRuntimeHeadersBeforeAttempt`, the off-peak / highspeed request
  auth, `hasRequestAuth` and `assertSameBoundModel` are not ported; every attempt resolves the
  bound model with the configured headers and key; no account access is carried.
- runner-stream.ts (run 4): `AccountRequestRetry` never claims (no extra attempts, no
  project-token recovery), no off-peak queue decision (`resolveOffPeakFailureDecision`), no
  `RuntimeHeadersRefreshError`, no `ModelRequestAuthMissing` pass-through (only the account
  auth refresh raises it).

## WAITS ON gates

- `crates/zc-adapters/src/model/model_execution.rs`, `create_language_model`, openai arm:
  `WAITS ON: crates/zc-aisdk/src/openai_provider.rs (create_openai, responses model)`; while
  absent the kind fails with `Unsupported Provider API type: openai-responses`.
- same function, anthropic arm: `WAITS ON: crates/zc-aisdk/src/anthropic_provider.rs
  (create_anthropic)`; while absent `Unsupported Provider API type: anthropic-messages`.
- The three helpers of the anthropic arm (`with_anthropic_authorization_header`, `has_header`,
  `normalize_anthropic_base_url`) carry `#[allow(dead_code)]` naming that gate.

- Removed in run 5: the three runner_stream.rs gates (runner_debug.rs exists) and the
  runner.rs `generate_text` gate (runner_generate.rs exists; the invented
  "Model generateText is not available" error is gone).

## Requests

- zc-aisdk (owner of crates/zc-aisdk): `create_openai` with a Responses language model
  (settings: api_key, base_url, fetch, headers) and `create_anthropic` (same settings), the two
  stub provider files. The gated calls name `OpenAIProviderSettings` /
  `AnthropicProviderSettings` and `provider.responses(model_id)` /
  `provider.language_model(model_id)`.
- ledger: a row for `request-observations.ts` is still requested (run 2).

## Probes

- `lanes/t15/stream_probe.ts` (run 4): six cases, all equal to the Rust test (see Run 4
  outcome). Only 127.0.0.1 is contacted; HOME = lanes/t15/scratch; dummy key
  `probe-dummy-key`; nothing is written (`git status --short lanes/t15` shows only the probe).
  Bun prints the SDK's own `AI_APICallError` dump to stderr for the 500 case (the AI SDK's
  default `onError`); it is not part of the compared output.
- run 5: `generate_probe.ts`, `model_io_probe.ts` (writes only under
  `lanes/t15/scratch/model-io-ts/<time>`; the Rust test under `lanes/t15/scratch/model-io-rs/
  <pid>-<nanos>`), `stream_probe2.ts`, `claims_probe.ts`. Same rules; see Run 5 outcome.

NEXT: nothing of the folder is left unwritten. Open: the two zc-aisdk provider factories
(Requests); a probe of anthropic_stream_compat end to end once `create_anthropic` exists.
