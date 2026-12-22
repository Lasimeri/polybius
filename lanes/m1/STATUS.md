# Lane m1 (zc-aisdk): status

Resume point: this file, then lanes/m1/API.md (public surface, design, not-ported list, how to
add a provider). Run 1 (2026-11-25): parts A, B, C done. Run 2 (2026-12-21): Anthropic messages
and OpenAI responses providers done; both gates in `model_execution.rs` open and proven.

## Run 2 (2026-12-21)

- A. Anthropic messages: DONE. Probe `lanes/m1/probe_anthropic.mjs` (25 stream + 7 generate
  cases); `tests/anthropic.rs` replays all 32 rows, 32 equal (request URL, method, body and
  headers byte for byte; call options, provider parts, `fullStream` parts, aggregates, generate
  results as JSON values). Gate: the `AiSdkProviderKind::Anthropic` arm of
  `create_language_model` is open; proven by
  `anthropic_kind_builds_the_messages_model_and_streams_from_a_scripted_server` (127.0.0.1
  server: path `/v1/messages`, `x-api-key` and `Authorization: Bearer`, body byte-exact, parts
  stream-start .. finish).
- B. OpenAI responses: DONE. Probe `lanes/m1/probe_openai_responses.mjs` (18 stream + 6
  generate cases); `tests/openai_responses.rs` replays all 24 rows, 24 equal. Gate: the
  `AiSdkProviderKind::OpenAI` arm is open; proven by
  `openai_kind_builds_the_responses_model_and_streams_from_a_scripted_server` (path
  `/v1/responses`, `Authorization: Bearer`, body byte-exact). With both arms open,
  `unsupported_provider_api_type` had no caller left and was removed (the match over the three
  kinds is exhaustive).

## Checks (last run, 2026-12-21)

- `ZC_LANE=m1 ./x mine -p zc-aisdk` and `-p zc-adapters`: no diagnostics in lane files; whole
  build 0 errors, 0 warnings.
- `ZC_LANE=m1 ./x clippy-mine -p zc-aisdk` and `-p zc-adapters`: no findings in lane files.
- `ZC_LANE=m1 ./x fmt-mine`: applied.
- `ZC_LANE=m1 timeout 300 ./x test -p zc-aisdk`: 69 passed, 0 failed (57 unit; 2 compat
  differential over 51 rows; 2 Anthropic over 32 rows; 2 OpenAI responses over 24 rows; 1 golden;
  5 socket).
- `ZC_LANE=m1 timeout 600 ./x test -p zc-adapters`: 198 passed, 0 failed (incl. the two gate
  proofs).
- Byte audit (tcc checker over the 17 changed files): 0 non-ASCII bytes, 0 U+2013/U+2014.

## Files

| file | state |
|---|---|
| src/types.rs | done (LanguageModelV3 spec, trait, parts, usage, warnings) |
| src/error.rs | done (AiError, ApiCallError, RetryError, NamedError) |
| src/fetch.rs | done (Fetch seam, NetFetch over zc_net, CannedFetch, BytesBody, FetchFailed) |
| src/http.rs | done (postJsonToApi, handlers, header helpers, JsonEventStream, parse/validate) |
| src/retry.rs | done (prepareRetries, exponential backoff, retry headers, Clock + cancel) |
| src/util.rs | done (base64, ids, camelCase, secureJsonParse, JsObject, js_number) |
| src/usage.rs | done |
| src/prompt.rs | done (ModelMessage, standardize, convert, detectMediaType); URL download not ported |
| src/tools.rs | done (tool set, prepare, parseToolCall, execute, approval) |
| src/output.rs | done (text, object) |
| src/stream_text.rs | done (worker thread + mailbox, consumer-side abort + event processor) |
| src/generate_text.rs | done (one step; StepResult shared with stream_text) |
| src/compat_provider.rs, compat_chat.rs, compat_prompt.rs, compat_stream.rs | done |
| src/anthropic_provider.rs | done (createAnthropic, env lookup injectable, per-call headers, LoadAPIKeyError) |
| src/anthropic_messages.rs | done (options/response/chunk schemas, getArgs, doGenerate, doStream with first-chunk check, usage, stop reasons, sanitizeJsonSchema, citations) |
| src/anthropic_prompt.rs | done (groupIntoBlocks, convertToAnthropicMessagesPrompt, ZCodium video patch) |
| src/anthropic_stream.rs | done (stream transform) |
| src/anthropic_tools.rs | done (prepareTools, all provider tool ids, CacheControlValidator, tool name mapping) |
| src/openai_chat*.rs | unused slot (no caller of createOpenAI(...).chat), one-line comment |
| src/openai_provider.rs | done (createOpenAI, responses model only, env lookup injectable) |
| src/openai_responses.rs | done (options/response/chunk schemas, getArgs, doGenerate, doStream, usage, finish reasons, capabilities, function tools) |
| src/openai_responses_prompt.rs | done (convertToOpenAIResponsesInput: store / item references / reasoning merge / function calls and outputs) |
| src/openai_responses_stream.rs | done (stream transform, reasoning summary part states, flush) |
| src/error.rs, src/util.rs | run 2 additive: `ApiCallError::response_body_value`, `JsObject::remove` |
| tests/stream_text.rs | done: runner + 39 stream + 12 generate cases from probe_compat.mjs |
| tests/golden.rs | done: req-001 body byte-identical (5 option-map keys excluded), UA = golden |
| tests/compat_chat.rs | done: 5 loopback socket tests |
| tests/anthropic.rs | done: 25 stream + 7 generate rows from probe_anthropic.mjs, all equal |
| tests/openai_responses.rs | done: 18 stream + 6 generate rows from probe_openai_responses.mjs, all equal |
| tests/openai_chat.rs | unused slot, one-line comment |
| crates/zc-adapters/src/model/model_execution.rs | both arms open, two scripted-server proof tests |

## Probes

- lanes/m1/probe_compat.mjs: source of every compat differential case (`./x js
  lanes/m1/probe_compat.mjs stream|generate [filter]`). Conventions: Date -> ISO or "$now";
  Error -> {name, message, fields}; first request body -> "$body"; default headers omitted;
  never-settling aggregates -> {"$pending":true}. bun 1.4.2: UA runtime `runtime/bun/1.4.2`,
  abort reason "The operation was aborted." (Node: "This operation was aborted").
- lanes/m1/probe_anthropic.mjs: same conventions, `createAnthropic` with `generateId` `src-N`;
  run as `HOME=$PWD/lanes/m1/scratch/home ./x js lanes/m1/probe_anthropic.mjs stream|generate
  [filter]`. Non-ASCII characters of a row are written as JSON `\u` escapes in the test file
  (ASCII-only `.rs` rule).

## Deviations (run 2, with reasons)

- Anthropic: content blocks and replayed results of tools ZCodium never registers (code
  execution, web fetch, tool search, advisor, MCP) are not ported: the response and chunk schemas
  do not list them (such a block fails validation), and an assistant prompt part replaying one
  produces the SDK's generic `provider executed tool result for tool <name> is not supported`
  warning. The only provider tool of the adapters is `anthropic.web_search_20260209`
  (tool-transform.ts), which is ported end to end; `prepareTools` maps every provider tool id.
- Anthropic: when the first stream event is a chunk that failed to parse (not an Anthropic
  `error` event), the thrown `APICallError` has `responseBody` `"{}"` (JavaScript prints the own
  fields of the parse error object there); not reachable with a valid server.
- OpenAI: the OpenAI provider tools and their items/events are not ported (no caller passes one;
  the adapters encode provider-native tools for the Anthropic kind only). A provider tool is
  skipped, as the SDK skips an id it does not know; their stream events fall into the SDK's own
  `unknown_chunk` fallback; their response items fail the response schema.
- OpenAI: `responseBody` of the `response.error` APICallError is the parsed object in the SDK;
  the port carries it in the new additive field `ApiCallError::response_body_value`.
- `create_anthropic` returns `Result` (the TypeScript factory throws for apiKey + authToken);
  the gated call site in `model_execution.rs` now takes `?` (call site adjusted to the port of
  the factory, as the brief decides).

## Findings (sources)

- Callers: createOpenAICompatible (openai-compatible kind), createOpenAI(...).responses (openai),
  createAnthropic (anthropic) in model-execution.ts; options in runner-options.ts (maxRetries 0,
  allowSystemInMessages true, includeRawChunks, experimental_include, Output.object for generate).
- Anthropic provider options set by the adapters: `structuredOutputMode: "outputFormat"` (schema
  requests), `metadata.userId`, per-part `cacheControl`, reasoning `signature` (empty for unsigned
  blocks), tool `eagerInputStreaming: false` / `deferLoading`, `custom` tool-reference parts.
- @ai-sdk/openai-compatible resolves nested provider-utils 4.0.39 / provider 3.0.14;
  @ai-sdk/anthropic and @ai-sdk/openai resolve top-level provider-utils 4.0.27.
- ZCodium patches: compat video/* -> video_url (ported); anthropic video block (ported, verified
  by the prompt_conversion row).
- Golden UA "ZCode/0.17.0 ai-sdk/provider-utils/4.0.39 runtime/node.js/26": the call header
  User-Agent overrides the provider's; reproduced exactly (also for Anthropic: row
  settings_and_provider_options).
- Documented differences (API.md section 5): JSON parse cause text; parts queued at a stream
  error are delivered; tool execute results inline; worker reads one provider part ahead.

## Requests

- None.

## Open

- Not verified against Node itself (the probes run under bun as the brief prescribes); the
  runtime-dependent strings are parameters (UA runtime, abort reason text comes from CancelReason).
