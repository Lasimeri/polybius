// Differential probe for the Anthropic messages provider of zc-aisdk (lane m1): runs the real
// AI SDK (ai 6.0.193 + @ai-sdk/anthropic 3.0.81 with ZCodium's video patch, top-level
// provider-utils 4.0.27) without network. A copy of probe_compat.mjs with `createAnthropic`:
// every case is defined here once (input JSON); the probe runs it through a recording fetch with
// canned responses and prints Rust table rows `("name", r#"input"#, r#"expect"#),` that
// crates/zc-aisdk/tests/anthropic.rs replays through the fetch seam.
//
// Run: HOME=$PWD/lanes/m1/scratch/home ./x js lanes/m1/probe_anthropic.mjs [stream|generate] [filter]
import { streamText, generateText, jsonSchema, tool, Output } from "ai";
import { createAnthropic, anthropic } from "@ai-sdk/anthropic";

const enc = new TextEncoder();
const NOW_WINDOW_MS = 600_000;

// ---------- serialization (the conventions the Rust side mirrors) ----------
const ERROR_KEYS = ["statusCode", "isRetryable", "url", "requestBodyValues", "responseHeaders",
  "responseBody", "data", "reason", "text", "value", "toolName", "toolInput", "functionality",
  "argument", "availableTools"];
function ser(v) {
  if (v === undefined) return undefined;
  if (v === null) return null;
  if (v instanceof Date) {
    return Math.abs(v.getTime() - Date.now()) < NOW_WINDOW_MS ? "$now" : v.toISOString();
  }
  if (v instanceof Error) {
    const out = { name: v.name, message: v.message };
    for (const k of ERROR_KEYS) if (v[k] !== undefined) out[k] = ser(v[k]);
    if (v.errors !== undefined) out.errors = v.errors.map(ser);
    if (v.cause instanceof Error) out.cause = ser(v.cause);
    return out;
  }
  if (v instanceof Uint8Array) return { $bytes: Buffer.from(v).toString("base64") };
  if (Array.isArray(v)) return v.map((x) => (x === undefined ? null : ser(x)));
  if (typeof v === "object") {
    const out = {};
    for (const [k, x] of Object.entries(v)) {
      if (k === "abortSignal") continue;
      const s = ser(x);
      if (s !== undefined) out[k] = s;
    }
    return out;
  }
  return v;
}

// ---------- canned responses ----------
const sse = (...events) => events.map((x) => typeof x === "string" ? `data: ${x}\n\n`
  : `event: ${x.type}\ndata: ${JSON.stringify(x)}\n\n`).join("");
const SSE_HEADERS = { "content-type": "text/event-stream", "request-id": "req-1" };
const JSON_HEADERS = { "content-type": "application/json", "request-id": "req-1" };
const ok = (body, split = 7, extra = {}) => ({ status: 200, statusText: "OK", headers: SSE_HEADERS, body, split, ...extra });
const okJson = (obj) => ({ status: 200, statusText: "OK", headers: JSON_HEADERS, body: JSON.stringify(obj), split: 0 });

const START = (usage = { input_tokens: 10, output_tokens: 1 }, extra = {}) => ({ type: "message_start",
  message: { id: "msg_1", type: "message", role: "assistant", model: "claude-test", content: [], stop_reason: null,
    stop_sequence: null, usage, ...extra } });
const PING = { type: "ping" };
const BSTART = (index, content_block) => ({ type: "content_block_start", index, content_block });
const DELTA = (index, delta) => ({ type: "content_block_delta", index, delta });
const BSTOP = (index) => ({ type: "content_block_stop", index });
const MDELTA = (stop_reason, usage = { output_tokens: 5 }, extra = {}) => ({ type: "message_delta",
  delta: { stop_reason, stop_sequence: null, ...extra }, usage });
const MSTOP = { type: "message_stop" };
const TEXT = (index, ...pieces) => [BSTART(index, { type: "text", text: "" }),
  ...pieces.map((t) => DELTA(index, { type: "text_delta", text: t })), BSTOP(index)];
const TEXT_OK = ok(sse(START(), ...TEXT(0, "ok"), MDELTA("end_turn"), MSTOP));

const PROVIDER = { baseURL: "http://127.0.0.1:9/v1", apiKey: "test-key", headers: { "X-Provider": "p1" } };
const HI = [{ role: "user", content: "Hi" }];
const WEATHER = { get_weather: { description: "Get the weather", inputSchema: { type: "object",
  properties: { city: { type: "string" } }, required: ["city"], additionalProperties: false } } };
const FS_TOOLS = {
  read: { description: "Read a file", inputSchema: { type: "object", properties: { path: { type: "string" } } } },
  write: { description: "Write", inputSchema: { type: "object", properties: { x: { type: "number" } } } },
};
const WEB_SEARCH = { web_search: { provider: "anthropic.web_search_20260209",
  args: { maxUses: 8, allowedDomains: ["example.com"] } } };
const ERR = (type, message) => ({ type: "error", error: { type, message } });

const STREAM_CASES = [
  { name: "text_basic", call: { messages: HI }, responses: [ok(sse(START(), PING,
    ...TEXT(0, "Hel", "lo w\u00f6rld \u{1D11E}"), MDELTA("end_turn"), MSTOP), 7)] },
  { name: "thinking_signature_redacted", call: { messages: HI, maxOutputTokens: 1000, temperature: 0.5, topK: 3,
    providerOptions: { anthropic: { thinking: { type: "enabled", budgetTokens: 2048 } } } }, responses: [ok(sse(
    START(), BSTART(0, { type: "thinking", thinking: "", signature: "" }),
    DELTA(0, { type: "thinking_delta", thinking: "Let me" }), DELTA(0, { type: "thinking_delta", thinking: " think" }),
    DELTA(0, { type: "signature_delta", signature: "sig-abc" }), BSTOP(0),
    BSTART(1, { type: "redacted_thinking", data: "opaque-data" }), BSTOP(1),
    ...TEXT(2, "Answer"), MDELTA("end_turn", { output_tokens: 20 }), MSTOP), 11)] },
  { name: "thinking_without_budget", call: { messages: HI,
    providerOptions: { anthropic: { thinking: { type: "enabled" }, sendReasoning: false } } }, responses: [TEXT_OK] },
  { name: "tool_one", call: { messages: HI, tools: WEATHER }, responses: [ok(sse(START(),
    BSTART(0, { type: "tool_use", id: "toolu_1", name: "get_weather", input: {} }),
    DELTA(0, { type: "input_json_delta", partial_json: "" }),
    DELTA(0, { type: "input_json_delta", partial_json: "{\"city\":" }),
    DELTA(0, { type: "input_json_delta", partial_json: "\"Paris\"}" }), BSTOP(0),
    MDELTA("tool_use"), MSTOP), 5)] },
  { name: "tool_parallel", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(START(),
    ...TEXT(0, "Let me check."),
    BSTART(1, { type: "tool_use", id: "toolu_a", name: "read", input: {} }),
    DELTA(1, { type: "input_json_delta", partial_json: "{\"path\":\"a\"}" }), BSTOP(1),
    BSTART(2, { type: "tool_use", id: "toolu_b", name: "write", input: {} }), BSTOP(2),
    MDELTA("tool_use"), MSTOP), 3)] },
  { name: "usage_cache_tokens", call: { messages: HI }, responses: [ok(sse(
    START({ input_tokens: 12, cache_creation_input_tokens: 100, cache_read_input_tokens: 50, output_tokens: 1,
      service_tier: "standard" }),
    ...TEXT(0, "cached"), MDELTA("max_tokens", { output_tokens: 9, cache_read_input_tokens: 60 }), MSTOP), 40)] },
  { name: "stop_sequence", call: { messages: HI, stopSequences: ["END"] }, responses: [ok(sse(START(),
    ...TEXT(0, "x"), MDELTA("stop_sequence", { output_tokens: 2 }, { stop_sequence: "END" }), MSTOP), 40)] },
  { name: "refusal_and_unknown_stop", call: { messages: HI }, responses: [ok(sse(START(),
    ...TEXT(0, "no"), MDELTA("refusal"), MSTOP), 40)] },
  { name: "http_400_error", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 400, statusText: "Bad Request",
    headers: JSON_HEADERS, body: JSON.stringify(ERR("invalid_request_error", "max_tokens: too large")), split: 0 }] },
  { name: "http_529_overloaded", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 529, statusText: "",
    headers: JSON_HEADERS, body: JSON.stringify(ERR("overloaded_error", "Overloaded")), split: 0 }] },
  { name: "http_401_not_json", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 401,
    statusText: "Unauthorized", headers: { "content-type": "text/plain" }, body: "denied", split: 0 }] },
  { name: "overloaded_first_event", call: { messages: HI, maxRetries: 0 }, responses: [ok(sse(
    ERR("overloaded_error", "Overloaded")), 40)] },
  { name: "api_error_first_event_raw", call: { messages: HI, maxRetries: 0, includeRawChunks: true },
    responses: [ok(sse(ERR("api_error", "Internal")), 40)] },
  { name: "overloaded_mid_stream", call: { messages: HI }, responses: [ok(sse(START(),
    BSTART(0, { type: "text", text: "" }), DELTA(0, { type: "text_delta", text: "par" }),
    ERR("overloaded_error", "Overloaded")), 17)] },
  { name: "raw_chunks", call: { messages: HI, includeRawChunks: true }, responses: [ok(sse(START(), PING,
    ...TEXT(0, "r"), MDELTA("end_turn"), MSTOP), 40)] },
  { name: "malformed_chunk", call: { messages: HI }, responses: [ok(sse(START(), "{not json}",
    ...TEXT(0, "a"), MDELTA("end_turn"), MSTOP), 40)] },
  { name: "web_search_provider_tool", call: { messages: HI, tools: WEB_SEARCH }, responses: [ok(sse(START(),
    BSTART(0, { type: "server_tool_use", id: "srvtoolu_1", name: "web_search", input: {} }),
    DELTA(0, { type: "input_json_delta", partial_json: "{\"query\":\"rust\"}" }), BSTOP(0),
    BSTART(1, { type: "web_search_tool_result", tool_use_id: "srvtoolu_1", content: [
      { type: "web_search_result", url: "https://example.com/a", title: "A", encrypted_content: "enc-a", page_age: "1 day" },
      { type: "web_search_result", url: "https://example.com/b", title: "B", encrypted_content: "enc-b" }] }), BSTOP(1),
    BSTART(2, { type: "text", text: "" }),
    DELTA(2, { type: "citations_delta", citation: { type: "web_search_result_location", cited_text: "c",
      url: "https://example.com/a", title: "A", encrypted_index: "ei" } }),
    DELTA(2, { type: "text_delta", text: "Rust is" }), BSTOP(2),
    MDELTA("end_turn", { output_tokens: 30, server_tool_use: { web_search_requests: 1 } }), MSTOP), 23)] },
  { name: "web_search_error_result", call: { messages: HI, tools: WEB_SEARCH }, responses: [ok(sse(START(),
    BSTART(0, { type: "server_tool_use", id: "srvtoolu_2", name: "web_search", input: { query: "q" } }), BSTOP(0),
    BSTART(1, { type: "web_search_tool_result", tool_use_id: "srvtoolu_2",
      content: { type: "web_search_tool_result_error", error_code: "max_uses_exceeded" } }), BSTOP(1),
    MDELTA("end_turn"), MSTOP), 40)] },
  { name: "prompt_conversion", call: {
    system: "System prompt",
    messages: [
      { role: "system", content: "Cached system", providerOptions: { anthropic: { cacheControl: { type: "ephemeral" } } } },
      { role: "user", content: "plain" },
      { role: "user", content: [
        { type: "text", text: "look" },
        { type: "image", image: "iVBORw0KGgoAAAANSUhEUg==", mediaType: "image/png" },
        { type: "file", data: "JVBERi0xLjQ=", mediaType: "application/pdf", filename: "spec.pdf" },
        { type: "file", data: "aGVsbG8gd29ybGQ=", mediaType: "text/plain" },
        { type: "file", data: "AAAAGGZ0eXBtcDQy", mediaType: "video/mp4" },
        { type: "text", text: "cached part", providerOptions: { anthropic: { cacheControl: { type: "ephemeral", ttl: "1h" } } } },
      ] },
      { role: "assistant", content: [
        { type: "reasoning", text: "thinking...", providerOptions: { anthropic: { signature: "sig-1" } } },
        { type: "reasoning", text: "", providerOptions: { anthropic: { redactedData: "red-1" } } },
        { type: "reasoning", text: "unsigned" },
        { type: "text", text: "Calling tools" },
        { type: "tool-call", toolCallId: "toolu_1", toolName: "get_weather", input: { city: "Paris" } },
        { type: "tool-call", toolCallId: "toolu_2", toolName: "get_weather", input: { city: "Rome" } },
        { type: "tool-call", toolCallId: "toolu_3", toolName: "get_weather", input: { city: "Oslo" } },
      ] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "toolu_1", toolName: "get_weather", output: { type: "text", value: "sunny" } },
        { type: "tool-result", toolCallId: "toolu_2", toolName: "get_weather", output: { type: "json", value: { t: 21.5 } } },
        { type: "tool-result", toolCallId: "toolu_3", toolName: "get_weather", output: { type: "content", value: [
          { type: "text", text: "see image" }, { type: "image-data", data: "iVBORw0KGgo=", mediaType: "image/png" },
          { type: "custom", providerOptions: { anthropic: { type: "tool-reference", toolName: "read" } } }] },
          providerOptions: { anthropic: { cacheControl: { type: "ephemeral" } } } },
      ] },
      { role: "assistant", content: [{ type: "tool-call", toolCallId: "toolu_4", toolName: "get_weather", input: {} }] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "toolu_4", toolName: "get_weather", output: { type: "error-text", value: "boom" } },
      ] },
      { role: "assistant", content: [{ type: "tool-call", toolCallId: "toolu_5", toolName: "get_weather", input: {} }] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "toolu_5", toolName: "get_weather", output: { type: "execution-denied" } },
      ] },
      { role: "user", content: "next" },
      { role: "assistant", content: "prefill  " },
    ],
    allowSystemInMessages: true,
  }, responses: [TEXT_OK] },
  { name: "settings_and_provider_options", model: "claude-sonnet-4-5", call: { messages: HI, maxOutputTokens: 512,
    temperature: 1.5, topP: 0.9, topK: 40, presencePenalty: 0.1, frequencyPenalty: -0.2, stopSequences: ["END"], seed: 7,
    headers: { "User-Agent": "ZCode/0.17.0", "X-Session": "s1", "anthropic-beta": "beta-a, Beta-B" },
    providerOptions: { anthropic: { metadata: { userId: "u-1" }, effort: "high", cacheControl: { type: "ephemeral" },
      anthropicBeta: ["beta-c"], disableParallelToolUse: true } } }, responses: [TEXT_OK] },
  { name: "tool_choice_required_and_options", call: { messages: HI, toolChoice: "required",
    tools: { get_weather: { ...WEATHER.get_weather, strict: true,
      providerOptions: { anthropic: { eagerInputStreaming: false, deferLoading: true, cacheControl: { type: "ephemeral" } } } },
      read: FS_TOOLS.read } }, responses: [TEXT_OK] },
  { name: "tool_choice_specific", call: { messages: HI, toolChoice: { type: "tool", toolName: "read" }, tools: FS_TOOLS },
    responses: [TEXT_OK] },
  { name: "tool_choice_none", call: { messages: HI, toolChoice: "none", tools: FS_TOOLS }, responses: [TEXT_OK] },
  { name: "invalid_provider_options", call: { messages: HI, maxRetries: 0,
    providerOptions: { anthropic: { thinking: { type: "bogus" } } } }, responses: [TEXT_OK] },
  { name: "abort_mid_stream", call: { messages: HI }, abortAfterParts: 4, responses: [ok(sse(START(),
    BSTART(0, { type: "text", text: "" }), DELTA(0, { type: "text_delta", text: "par" }),
    DELTA(0, { type: "text_delta", text: "tial" })), 6, { hang: true })] },
];

const MSG = (content, stop_reason = "end_turn", usage = { input_tokens: 5, output_tokens: 2 }, extra = {}) => ({
  id: "msg_9", type: "message", role: "assistant", model: "claude-test-0613", content, stop_reason,
  stop_sequence: null, usage, ...extra });
const GEN_CASES = [
  { name: "gen_text", call: { messages: HI }, responses: [okJson(MSG([{ type: "text", text: "Hello!" }]))] },
  { name: "gen_thinking_tools_cache", call: { messages: HI, tools: FS_TOOLS }, responses: [okJson(MSG([
    { type: "thinking", thinking: "need files", signature: "sig-g" },
    { type: "redacted_thinking", data: "red-g" },
    { type: "text", text: "Reading." },
    { type: "tool_use", id: "toolu_r", name: "read", input: { path: "a" } },
    { type: "tool_use", id: "toolu_w", name: "write", input: { x: 2 } }], "tool_use",
    { input_tokens: 50, output_tokens: 20, cache_creation_input_tokens: 30, cache_read_input_tokens: 10 }))] },
  { name: "gen_web_search", call: { messages: HI, tools: WEB_SEARCH }, responses: [okJson(MSG([
    { type: "server_tool_use", id: "srvtoolu_g", name: "web_search", input: { query: "q" } },
    { type: "web_search_tool_result", tool_use_id: "srvtoolu_g", content: [
      { type: "web_search_result", url: "https://example.com/g", title: "G", encrypted_content: "enc-g", page_age: null }] },
    { type: "text", text: "Found.", citations: [{ type: "web_search_result_location", cited_text: "g",
      url: "https://example.com/g", title: "G", encrypted_index: "eg" }] }]))] },
  { name: "gen_http_529", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 529, statusText: "",
    headers: JSON_HEADERS, body: JSON.stringify(ERR("overloaded_error", "Overloaded")), split: 0 }] },
  { name: "gen_invalid_json_response", call: { messages: HI }, responses: [{ status: 200, statusText: "OK",
    headers: JSON_HEADERS, body: "{\"content\": [", split: 0 }] },
  { name: "gen_output_format", call: { messages: HI, providerOptions: { anthropic: { structuredOutputMode: "outputFormat" } },
    output: { schema: { type: "object", properties: { a: { type: "number", minimum: 1 }, d: { type: "string",
      format: "date" } }, required: ["a"] } } },
    responses: [okJson(MSG([{ type: "text", text: "{\"a\":1}" }]))] },
  { name: "gen_output_json_tool", call: { messages: HI, output: { schema: { type: "object",
    properties: { a: { type: "number" } } } } },
    responses: [okJson(MSG([{ type: "tool_use", id: "toolu_j", name: "json", input: { a: 2 } }], "tool_use"))] },
];

// ---------- the recording fetch ----------
function makeFetch(def, log, abortHook) {
  let i = 0;
  return async (url, init) => {
    log.push({ url: String(url), method: init.method, headers: init.headers, body: init.body });
    const r = def.responses[Math.min(i++, def.responses.length - 1)];
    const bytes = enc.encode(r.body);
    const chunks = [];
    if (r.split > 0) for (let p = 0; p < bytes.length; p += r.split) chunks.push(bytes.slice(p, p + r.split));
    else if (bytes.length > 0) chunks.push(bytes);
    let n = 0;
    const signal = init.signal;
    const stream = new ReadableStream({
      start(ctl) {
        signal?.addEventListener("abort", () => {
          try { ctl.error(new DOMException("This operation was aborted", "AbortError")); } catch {}
        });
      },
      async pull(ctl) {
        if (n < chunks.length) { ctl.enqueue(chunks[n++]); return; }
        if (r.hang) { abortHook.ready = true; await new Promise(() => {}); }
        ctl.close();
      },
    });
    return new Response(stream, { status: r.status, statusText: r.statusText, headers: r.headers });
  };
}

function buildTools(defs) {
  if (!defs) return undefined;
  const out = {};
  for (const [name, d] of Object.entries(defs)) {
    if (d.provider === "anthropic.web_search_20260209") { out[name] = anthropic.tools.webSearch_20260209(d.args); continue; }
    const t = { description: d.description, inputSchema: jsonSchema(d.inputSchema) };
    if (d.strict !== undefined) t.strict = d.strict;
    if (d.providerOptions !== undefined) t.providerOptions = d.providerOptions;
    out[name] = tool(t);
  }
  return out;
}

function recordingModel(real, rec) {
  return {
    specificationVersion: "v3", provider: real.provider, modelId: real.modelId, supportedUrls: real.supportedUrls,
    async doGenerate(o) { rec.providerCall = ser(o); const r = await real.doGenerate(o); rec.providerResult = ser(r); return r; },
    async doStream(o) {
      rec.providerCall = ser(o);
      const r = await real.doStream(o);
      rec.providerParts = [];
      return { ...r, stream: r.stream.pipeThrough(new TransformStream({
        transform(c, ctl) { rec.providerParts.push(ser(c)); ctl.enqueue(c); } })) };
    },
  };
}

async function settle(p) {
  const pending = Symbol("pending");
  try {
    const v = await Promise.race([p, new Promise((r) => setTimeout(() => r(pending), 300))]);
    return v === pending ? { $pending: true } : ser(v);
  } catch (e) { return { $rejected: ser(e) }; }
}

async function runCase(def, mode) {
  const log = [];
  const abortHook = { ready: false };
  const rec = {};
  let s = 0;
  const provider = createAnthropic({ ...PROVIDER, fetch: makeFetch(def, log, abortHook), generateId: () => `src-${s++}` });
  const model = recordingModel(provider(def.model ?? "mock-model"), rec);
  let n = 0;
  const call = { ...def.call };
  const controller = new AbortController();
  const options = { model, ...call, tools: buildTools(call.tools), abortSignal: controller.signal,
    output: call.output ? Output.object({ schema: jsonSchema(call.output.schema) }) : undefined,
    _internal: { generateId: () => `id-${n++}` }, onError: () => {} };
  const expect = {};
  if (mode === "stream") {
    const result = streamText(options);
    const parts = [];
    try {
      for await (const part of result.fullStream) {
        parts.push(ser(part));
        if (def.abortAfterParts !== undefined && parts.length === def.abortAfterParts) controller.abort();
      }
    } catch (e) { expect.thrown = ser(e); }
    expect.parts = parts;
    expect.aggregate = {
      text: await settle(result.text), reasoning: await settle(result.reasoning),
      finishReason: await settle(result.finishReason), rawFinishReason: await settle(result.rawFinishReason),
      usage: await settle(result.usage), totalUsage: await settle(result.totalUsage),
      toolCalls: await settle(result.toolCalls), toolResults: await settle(result.toolResults),
      providerMetadata: await settle(result.providerMetadata), warnings: await settle(result.warnings),
      request: await settle(result.request), response: await settle(result.response.then((r) => ({ ...r, messages: undefined }))),
    };
  } else {
    try {
      const r = await generateText(options);
      let output;
      try { output = ser(r.output); } catch (e) { output = { $rejected: ser(e) }; }
      expect.result = ser({ text: r.text, reasoningText: r.reasoningText, reasoning: r.reasoning, content: r.content,
        finishReason: r.finishReason, rawFinishReason: r.rawFinishReason, usage: r.usage, totalUsage: r.totalUsage,
        toolCalls: r.toolCalls, toolResults: r.toolResults, warnings: r.warnings, providerMetadata: r.providerMetadata,
        request: r.request, response: { ...r.response, messages: undefined } });
      expect.result.output = output;
    } catch (e) { expect.thrown = ser(e); }
  }
  expect.requests = log.map((r) => {
    const out = { url: r.url, method: r.method, body: r.body };
    if (JSON.stringify(r.headers) !== JSON.stringify(DEFAULT_HEADERS)) out.headers = r.headers;
    return out;
  });
  if (rec.providerCall && PROVIDER_CALL.has(def.name)) expect.providerCall = rec.providerCall;
  if (rec.providerParts) expect.providerParts = rec.providerParts;
  if (rec.providerResult) expect.providerResult = rec.providerResult;
  if (mode === "stream" && !AGGREGATE.has(def.name)) delete expect.aggregate;
  return substituteBody(expect, log[0]?.body);
}

const AGGREGATE = new Set(["text_basic", "thinking_signature_redacted", "tool_parallel", "usage_cache_tokens",
  "overloaded_mid_stream", "http_400_error", "web_search_provider_tool", "abort_mid_stream", "overloaded_first_event"]);
const PROVIDER_CALL = new Set(["text_basic", "prompt_conversion", "settings_and_provider_options", "tool_one",
  "tool_choice_required_and_options", "web_search_provider_tool", "gen_text", "gen_output_format"]);
const DEFAULT_HEADERS = { "anthropic-version": "2023-06-01", "content-type": "application/json",
  "user-agent": `ai-sdk/anthropic/3.0.81 ai-sdk/provider-utils/4.0.27 runtime/bun/${Bun.version}`,
  "x-api-key": "test-key", "x-provider": "p1" };

function substituteBody(value, bodyText) {
  if (bodyText === undefined) return value;
  const walk = (v) => {
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === "object") {
      const out = {};
      for (const [k, x] of Object.entries(v)) {
        out[k] = (k === "body" || k === "requestBodyValues") && x && typeof x === "object"
          && JSON.stringify(x) === bodyText ? "$body" : walk(x);
      }
      return out;
    }
    return v;
  };
  return walk(value);
}

function rsRaw(s) {
  let hashes = "#";
  while (s.includes(`"${hashes}`)) hashes += "#";
  return `r${hashes}"${s}"${hashes}`;
}

const mode = process.argv[2] ?? "stream";
const filter = process.argv[3];
const cases = mode === "stream" ? STREAM_CASES : GEN_CASES;
for (const def of cases) {
  if (filter && !def.name.includes(filter)) continue;
  const input = { mode, model: def.model ?? "mock-model", provider: PROVIDER, call: def.call, responses: def.responses,
    abortAfterParts: def.abortAfterParts };
  const expect = await runCase(def, mode);
  console.log(`    (\n        "${def.name}",\n        ${rsRaw(JSON.stringify(input))},\n        ${rsRaw(JSON.stringify(expect))},\n    ),`);
}
