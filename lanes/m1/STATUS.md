# Lane m1 (zc-aisdk): status

Resume point: this file, then lanes/m1/API.md (public surface, design, not-ported list, how to
add a provider). State on 2026-11-25: parts A, B, C done; all checks clean.

## Checks (last run)

- `ZC_LANE=m1 ./x mine -p zc-aisdk`: no diagnostics in lane files; whole build 0 errors, 0 warnings.
- `ZC_LANE=m1 ./x clippy-mine -p zc-aisdk`: no findings.
- `ZC_LANE=m1 ./x fmt-mine`: applied.
- `ZC_LANE=m1 timeout 300 ./x test -p zc-aisdk`: 55 passed, 0 failed (47 unit, 2 differential
  over 51 probe cases, 1 golden, 5 socket); 5 consecutive runs 55/55.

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
| src/openai_chat*.rs | unused slot (no caller of createOpenAI(...).chat), one-line comment |
| src/openai_provider.rs, openai_responses*.rs, anthropic_*.rs | reserved for the next lanes, one-line comment |
| tests/stream_text.rs | done: runner + 39 stream + 12 generate cases from probe_compat.mjs |
| tests/golden.rs | done: req-001 body byte-identical (5 option-map keys excluded), UA = golden |
| tests/compat_chat.rs | done: 5 loopback socket tests |
| tests/openai_chat.rs, openai_responses.rs, anthropic.rs | slots, one-line comment |

## Probes

- lanes/m1/probe_compat.mjs: source of every differential case (`./x js lanes/m1/probe_compat.mjs
  stream|generate [filter]`). Conventions: Date -> ISO or "$now"; Error -> {name, message,
  fields}; first request body -> "$body"; default headers omitted; never-settling aggregates ->
  {"$pending":true}. bun 1.4.2: UA runtime `runtime/bun/1.4.2`, abort reason "The operation was
  aborted." (Node: "This operation was aborted").

## Findings (sources)

- Callers: createOpenAICompatible (openai-compatible kind), createOpenAI(...).responses (openai),
  createAnthropic (anthropic) in model-execution.ts; options in runner-options.ts (maxRetries 0,
  allowSystemInMessages true, includeRawChunks, experimental_include, Output.object for generate).
- @ai-sdk/openai-compatible resolves nested provider-utils 4.0.39 / provider 3.0.14;
  @ai-sdk/anthropic and @ai-sdk/openai resolve top-level provider-utils 4.0.27.
- ZCodium patches: compat video/* -> video_url (ported, verified by prompt_conversion);
  anthropic video block (next lane).
- Golden UA "ZCode/0.17.0 ai-sdk/provider-utils/4.0.39 runtime/node.js/26": the call header
  User-Agent overrides the provider's (combineHeaders keeps both spellings, normalizeHeaders lets
  the later win), so the openai-compatible suffix disappears; reproduced exactly.
- Documented differences (API.md section 5): JSON parse cause text; parts queued at a stream
  error are delivered; tool execute results inline; worker reads one provider part ahead.

## Open

- Anthropic messages and OpenAI responses providers (next lanes; API.md section 6).
- Not verified against Node itself (the probe runs under bun as the brief prescribes); the
  runtime-dependent strings are parameters (UA runtime, abort reason text comes from CancelReason).
- No requests (REQUESTS.md not needed).
