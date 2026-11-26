// Differential probe for zc-aisdk (lane m1): runs the real AI SDK (ai 6.0.193 +
// @ai-sdk/openai-compatible 2.0.60 with its nested provider-utils 4.0.39) without network.
// Every case is defined here once (input JSON); the probe runs it through a recording fetch with
// canned responses and prints Rust table rows `("name", r#"input"#, r#"expect"#),` that the Rust
// tests replay through the fetch seam of zc-aisdk.
//
// Run: ./x js lanes/m1/probe_compat.mjs [stream|generate] [case-name-filter]
import { streamText, generateText, jsonSchema, tool, Output } from "ai";
import { createOpenAICompatible } from "@ai-sdk/openai-compatible";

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
const C = (delta, finish = null, extra = {}) => ({
  id: "c1", created: 1700000000, model: "m", choices: [{ index: 0, delta, finish_reason: finish }], ...extra,
});
const U = (usage) => ({ id: "c1", created: 1700000000, model: "m", choices: [], usage });
const sse = (...items) => items.map((x) => `data: ${typeof x === "string" ? x : JSON.stringify(x)}\n\n`).join("");
const SSE_HEADERS = { "content-type": "text/event-stream", "x-request-id": "req-1" };
const JSON_HEADERS = { "content-type": "application/json", "x-request-id": "req-1" };
const ok = (body, split = 7, extra = {}) => ({ status: 200, statusText: "OK", headers: SSE_HEADERS, body, split, ...extra });
const okJson = (obj) => ({ status: 200, statusText: "OK", headers: JSON_HEADERS, body: JSON.stringify(obj), split: 0 });
const USAGE = { prompt_tokens: 10, completion_tokens: 3, total_tokens: 13 };
const TEXT_OK = ok(sse(C({ role: "assistant", content: "" }), C({ content: "ok" }), C({}, "stop"), U(USAGE), "[DONE]"));

const PROVIDER = { name: "mock", baseURL: "http://127.0.0.1:9/v1/", apiKey: "sk-test", includeUsage: true,
  supportsStructuredOutputs: false, headers: { "X-Provider": "p1" } };
const HI = [{ role: "user", content: "Hi" }];
const WEATHER = { get_weather: { description: "Get the weather", inputSchema: { type: "object",
  properties: { city: { type: "string" } }, required: ["city"], additionalProperties: false } } };
const FS_TOOLS = {
  read: { description: "Read a file", inputSchema: { type: "object", properties: { path: { type: "string" } } } },
  write: { description: "Write", inputSchema: { type: "object", properties: { x: { type: "number" } } } },
};

const STREAM_CASES = [
  { name: "text_basic", call: { messages: HI }, responses: [ok(sse(
    C({ role: "assistant", content: "" }), C({ content: "Hel" }), C({ content: "lo wörld \u{1F600}" }),
    C({}, "stop"), U(USAGE), "[DONE]"), 7)] },
  { name: "reasoning_then_text", call: { messages: HI }, responses: [ok(sse(
    C({ role: "assistant", reasoning_content: "Let me" }), C({ reasoning_content: " think" }),
    C({ reasoning: " more" }), C({ content: "Answer" }), C({}, "stop"),
    U({ prompt_tokens: 20, completion_tokens: 9, total_tokens: 29, prompt_tokens_details: { cached_tokens: 4 },
      completion_tokens_details: { reasoning_tokens: 2, accepted_prediction_tokens: 1, rejected_prediction_tokens: 0 } }),
    "[DONE]"), 11)] },
  { name: "tool_one", call: { messages: HI, tools: WEATHER }, responses: [ok(sse(
    C({ role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function",
      function: { name: "get_weather", arguments: "{\"city\":\"Paris\"}" } }] }),
    C({}, "tool_calls"), U(USAGE), "[DONE]"), 5)] },
  { name: "tool_parallel_split", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ role: "assistant", reasoning_content: "plan" }), C({ content: "Let me check." }),
    C({ tool_calls: [{ index: 0, id: "call_a", type: "function", function: { name: "read", arguments: "" } }] }),
    C({ tool_calls: [{ index: 0, function: { arguments: "{\"pa" } }] }),
    C({ tool_calls: [{ index: 1, id: "call_b", type: "function", function: { name: "write", arguments: "{\"x\":" } }] }),
    C({ tool_calls: [{ index: 0, function: { arguments: "th\":\"a\"}" } }] }),
    C({ tool_calls: [{ index: 1, function: { arguments: "1}" } }] }),
    C({}, "tool_calls"), U(USAGE), "[DONE]"), 3)] },
  { name: "tool_name_arrives_late", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, function: { arguments: "{\"path\"" } }] }),
    C({ tool_calls: [{ index: 0, id: "call_late", function: { arguments: ":\"b\"" } }] }),
    C({ tool_calls: [{ index: 0, function: { name: "read", arguments: "}" } }] }),
    C({}, "tool_calls"), "[DONE]"), 9)] },
  { name: "tool_without_index", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ id: "call_g1", function: { name: "read", arguments: "{\"path\":\"c\"}" },
      extra_content: { google: { thought_signature: "sig-1" } } }] }),
    C({ tool_calls: [{ id: "call_g2", function: { name: "write", arguments: "{}" } }] }),
    C({}, "stop"), "[DONE]"), 13)] },
  { name: "tool_late_name_missing", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, id: "call_x", function: { arguments: "{}" } }] }),
    C({}, "tool_calls"), "[DONE]"), 50)] },
  { name: "finish_length", call: { messages: HI }, responses: [ok(sse(C({ content: "x" }), C({}, "length"), "[DONE]"), 40)] },
  { name: "finish_content_filter", call: { messages: HI }, responses: [ok(sse(C({ content: "x" }), C({}, "content_filter"), "[DONE]"), 40)] },
  { name: "finish_function_call", call: { messages: HI }, responses: [ok(sse(C({ content: "x" }), C({}, "function_call"), "[DONE]"), 40)] },
  { name: "finish_unknown", call: { messages: HI }, responses: [ok(sse(C({ content: "x" }), C({}, "weird"), "[DONE]"), 40)] },
  { name: "finish_missing", call: { messages: HI }, responses: [ok(sse(C({ content: "x" }), "[DONE]"), 40)] },
  { name: "error_chunk_mid_stream", call: { messages: HI }, responses: [ok(sse(
    C({ content: "a" }), { error: { message: "Overloaded", type: "server_error", code: 529 } },
    C({ content: "b" }), C({}, "stop"), "[DONE]"), 17)] },
  { name: "malformed_json_chunk", call: { messages: HI }, responses: [ok(sse(
    C({ content: "a" }), "{not json}", C({}, "stop"), "[DONE]"), 17)] },
  { name: "invalid_schema_chunk", call: { messages: HI }, responses: [ok(sse(
    C({ content: "a" }), { choices: "nope" }, C({}, "stop"), "[DONE]"), 17)] },
  { name: "stream_ends_without_done", call: { messages: HI }, responses: [ok(sse(
    C({ content: "a" }), C({}, "stop"), U(USAGE)), 9)] },
  { name: "stream_ends_without_finish", call: { messages: HI }, responses: [ok(sse(C({ content: "a" })), 9)] },
  { name: "empty_stream", call: { messages: HI }, responses: [ok("", 9)] },
  { name: "http_400_json", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 400, statusText: "Bad Request",
    headers: JSON_HEADERS, body: JSON.stringify({ error: { message: "Invalid model", type: "invalid_request_error",
      param: null, code: "model_not_found" } }), split: 0 }] },
  { name: "http_400_not_json", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 400, statusText: "Bad Request",
    headers: { "content-type": "text/plain" }, body: "upstream exploded", split: 0 }] },
  { name: "http_429_retry_after", call: { messages: HI }, responses: [{ status: 429, statusText: "Too Many Requests",
    headers: { "content-type": "application/json", "retry-after": "0" }, body: JSON.stringify({ error: { message: "Rate limited" } }),
    split: 0 }, TEXT_OK] },
  { name: "http_500_then_ok", call: { messages: HI }, responses: [{ status: 500, statusText: "Internal Server Error",
    headers: { "retry-after-ms": "1" }, body: "", split: 0 }, TEXT_OK] },
  { name: "http_500_exhausted", call: { messages: HI, maxRetries: 1 }, responses: [{ status: 500,
    statusText: "Internal Server Error", headers: { "retry-after-ms": "1" }, body: "", split: 0 }] },
  { name: "http_401_not_retried", call: { messages: HI, maxRetries: 2 }, responses: [{ status: 401, statusText: "Unauthorized",
    headers: JSON_HEADERS, body: JSON.stringify({ error: { message: "Bad key", code: 401 } }), split: 0 }] },
  { name: "abort_mid_stream", call: { messages: HI }, abortAfterParts: 4, responses: [ok(sse(
    C({ role: "assistant", content: "" }), C({ content: "par" }), C({ content: "tial" })), 6, { hang: true })] },
  { name: "fetch_throws_custom", call: { messages: HI, maxRetries: 0 }, responses: [{ throws: { name: "ProviderBusinessError",
    message: "Quota exceeded" } }] },
  { name: "fetch_throws_network", call: { messages: HI, maxRetries: 0 }, responses: [{ throws: { name: "TypeError",
    message: "fetch failed", cause: "connect ECONNREFUSED 127.0.0.1:9" } }] },
  { name: "body_stream_error", call: { messages: HI }, responses: [ok(sse(C({ content: "a" }), C({ content: "b" })), 1000,
    { errorAfterChunks: 1, error: { name: "ProviderBusinessError", message: "stream rejected" } })] },
  { name: "raw_chunks", call: { messages: HI, includeRawChunks: true }, responses: [ok(sse(
    C({ content: "r" }), C({}, "stop"), U(USAGE), "[DONE]"), 40)] },
  { name: "prompt_conversion", call: {
    system: "System prompt",
    messages: [
      { role: "system", content: "Second system", providerOptions: { openaiCompatible: { cache: "s" } } },
      { role: "user", content: "plain" },
      { role: "user", content: [{ type: "text", text: "only text", providerOptions: { openaiCompatible: { x: 1 } } }] },
      { role: "user", content: [
        { type: "text", text: "look" },
        { type: "text", text: "" },
        { type: "image", image: "iVBORw0KGgoAAAANSUhEUg==", mediaType: "image/jpeg" },
        { type: "image", image: "/9j/4AAQSkZJRg==" },
        { type: "file", data: "JVBERi0xLjQ=", mediaType: "application/pdf" },
        { type: "file", data: "JVBERi0xLjQ=", mediaType: "application/pdf", filename: "spec.pdf" },
        { type: "file", data: "aGVsbG8gd29ybGQ=", mediaType: "text/plain" },
        { type: "file", data: "AAAAGGZ0eXBtcDQy", mediaType: "video/mp4" },
        { type: "file", data: "UklGRg==", mediaType: "audio/wav" },
        { type: "file", data: "SUQz", mediaType: "audio/mpeg", providerOptions: { openaiCompatible: { tag: "a" } } },
      ], providerOptions: { openaiCompatible: { name: "u1" } } },
      { role: "assistant", content: "plain answer" },
      { role: "assistant", content: [
        { type: "reasoning", text: "thinking..." },
        { type: "text", text: "Calling tools" },
        { type: "text", text: "" },
        { type: "tool-call", toolCallId: "call_1", toolName: "get_weather", input: { city: "Paris" } },
        { type: "tool-call", toolCallId: "call_2", toolName: "get_weather", input: { city: "Rome" },
          providerOptions: { google: { thoughtSignature: "sig" } } },
        { type: "tool-call", toolCallId: "call_3", toolName: "get_weather", input: { city: "Oslo" } },
        { type: "tool-call", toolCallId: "call_4", toolName: "get_weather", input: { city: "Bern" } },
        { type: "tool-call", toolCallId: "call_5", toolName: "get_weather", input: null },
      ] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_1", toolName: "get_weather", output: { type: "text", value: "sunny" } },
        { type: "tool-result", toolCallId: "call_2", toolName: "get_weather", output: { type: "json", value: { t: 21.5, ok: true } },
          providerOptions: { openaiCompatible: { k: "v" } } },
      ] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_3", toolName: "get_weather", output: { type: "content", value: [
          { type: "text", text: "see image" }, { type: "image-data", data: "iVBORw0KGgo=", mediaType: "image/png" },
          { type: "media", data: "AAAA", mediaType: "image/gif" }, { type: "media", data: "BBBB", mediaType: "application/zip" }] } },
        { type: "tool-result", toolCallId: "call_4", toolName: "get_weather", output: { type: "error-text", value: "boom" } },
        { type: "tool-result", toolCallId: "call_5", toolName: "get_weather", output: { type: "execution-denied" } },
      ] },
      { role: "assistant", content: [{ type: "tool-call", toolCallId: "call_6", toolName: "get_weather", input: {} }] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_6", toolName: "get_weather", output: { type: "error-json", value: { e: 1 } } },
      ] },
      { role: "assistant", content: [{ type: "tool-call", toolCallId: "call_7", toolName: "get_weather", input: {} }] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_7", toolName: "get_weather", output: { type: "execution-denied", reason: "user said no" } },
      ] },
      { role: "user", content: "next" },
    ],
    allowSystemInMessages: true,
  }, responses: [TEXT_OK] },
  { name: "settings_and_provider_options", call: { messages: HI, maxOutputTokens: 512, temperature: 0.5, topP: 0.9,
    topK: 40, presencePenalty: 0.1, frequencyPenalty: -0.2, stopSequences: ["END"], seed: 7,
    headers: { "User-Agent": "ZCode/0.17.0", "X-Session": "s1", "x-provider": "override" },
    providerOptions: { apiFormat: "openai-chat-completions",
      mock: { user: "u-1", reasoningEffort: "high", thinking: { type: "enabled" }, extra_body_field: 1.5 },
      openaiCompatible: { textVerbosity: "low", strictJsonSchema: false } } }, responses: [TEXT_OK] },
  { name: "tool_choice_required_strict", call: { messages: HI, toolChoice: "required",
    tools: { get_weather: { ...WEATHER.get_weather, strict: true } } }, responses: [TEXT_OK] },
  { name: "tool_choice_specific", call: { messages: HI, toolChoice: { type: "tool", toolName: "read" }, tools: FS_TOOLS },
    responses: [TEXT_OK] },
  { name: "tool_choice_none", call: { messages: HI, toolChoice: "none", tools: FS_TOOLS }, responses: [TEXT_OK] },
  { name: "tool_unknown_name", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, id: "call_u", function: { name: "nope", arguments: "{\"a\":1}" } }] }),
    C({}, "tool_calls"), "[DONE]"), 40)] },
  { name: "tool_bad_json", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, id: "call_b", function: { name: "read", arguments: "{bad" } }] }),
    C({}, "tool_calls"), "[DONE]"), 40)] },
  { name: "tool_empty_args", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, id: "call_e", function: { name: "read", arguments: "" } }] }),
    C({}, "tool_calls"), "[DONE]"), 40)] },
  { name: "tool_execute_and_approval", call: { messages: HI, tools: {
    run: { description: "Run", inputSchema: { type: "object" }, execute: { ok: true, n: 2 } },
    fail: { description: "Fail", inputSchema: { type: "object" }, executeError: "tool failed" },
    ask: { description: "Ask", inputSchema: { type: "object" }, needsApproval: true },
  } }, responses: [ok(sse(
    C({ tool_calls: [{ index: 0, id: "c_run", function: { name: "run", arguments: "{}" } }] }),
    C({ tool_calls: [{ index: 1, id: "c_fail", function: { name: "fail", arguments: "{}" } }] }),
    C({ tool_calls: [{ index: 2, id: "c_ask", function: { name: "ask", arguments: "{\"q\":1}" } }] }),
    C({}, "tool_calls"), U(USAGE), "[DONE]"), 40)] },
  { name: "include_request_body_false", call: { messages: HI, experimental_include: { requestBody: false } },
    responses: [TEXT_OK] },
];

const GEN_CASES = [
  { name: "gen_text", call: { messages: HI }, responses: [okJson({ id: "chatcmpl-9", object: "chat.completion",
    created: 1700000001, model: "mock-model-0613", choices: [{ index: 0, message: { role: "assistant", content: "Hello!" },
      finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 2, total_tokens: 7 } })] },
  { name: "gen_reasoning_tools", call: { messages: HI, tools: FS_TOOLS }, responses: [okJson({ id: "chatcmpl-10",
    created: 1700000002, model: "mock-model", choices: [{ index: 0, message: { role: "assistant", content: null,
      reasoning_content: "need files", tool_calls: [
        { id: "call_r", type: "function", function: { name: "read", arguments: "{\"path\":\"a\"}" } },
        { id: "call_w", type: "function", function: { name: "write", arguments: "{\"x\":2}" },
          extra_content: { google: { thought_signature: "ts" } } }] }, finish_reason: "tool_calls" }],
    usage: { prompt_tokens: 50, completion_tokens: 20, total_tokens: 70, prompt_tokens_details: { cached_tokens: 30 },
      completion_tokens_details: { reasoning_tokens: 5, accepted_prediction_tokens: 2, rejected_prediction_tokens: 1 } } })] },
  { name: "gen_no_usage_no_id", call: { messages: HI }, responses: [okJson({ choices: [{ message: { content: "" },
    finish_reason: null }] })] },
  { name: "gen_http_400", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 400, statusText: "Bad Request",
    headers: JSON_HEADERS, body: JSON.stringify({ error: { message: "Context too long", type: "invalid_request_error",
      code: "context_length_exceeded" } }), split: 0 }] },
  { name: "gen_invalid_json_response", call: { messages: HI }, responses: [{ status: 200, statusText: "OK",
    headers: JSON_HEADERS, body: "{\"choices\": [", split: 0 }] },
  { name: "gen_schema_mismatch_response", call: { messages: HI }, responses: [okJson({ choices: [{ message: { content: 5 } }] })] },
  { name: "gen_429_then_ok", call: { messages: HI }, responses: [{ status: 429, statusText: "Too Many Requests",
    headers: { "retry-after": "0.001" }, body: "", split: 0 }, okJson({ id: "x", created: 1, model: "m",
      choices: [{ message: { content: "late" }, finish_reason: "stop" }] })] },
  { name: "gen_output_object_structured", provider: { supportsStructuredOutputs: true }, call: { messages: HI,
    output: { schema: { type: "object", properties: { a: { type: "number" } }, required: ["a"] } } },
    responses: [okJson({ choices: [{ message: { content: "{\"a\":1}" }, finish_reason: "stop" }] })] },
  { name: "gen_output_object_json_mode", call: { messages: HI,
    output: { schema: { type: "object", properties: { a: { type: "number" } } } } },
    responses: [okJson({ choices: [{ message: { content: "{\"a\":2}" }, finish_reason: "stop" }] })] },
  { name: "gen_output_object_not_json", call: { messages: HI, output: { schema: { type: "object" } } },
    responses: [okJson({ choices: [{ message: { content: "not json" }, finish_reason: "stop" }] })] },
  { name: "gen_output_object_length", call: { messages: HI, output: { schema: { type: "object" } } },
    responses: [okJson({ choices: [{ message: { content: "{\"a\"" }, finish_reason: "length" }] })] },
  { name: "gen_execute_tool", call: { messages: HI, tools: { run: { description: "Run",
    inputSchema: { type: "object" }, execute: "done" } } }, responses: [okJson({ choices: [{ message: {
      content: "running", tool_calls: [{ id: "c1", function: { name: "run", arguments: "{\"a\":1}" } }] },
    finish_reason: "tool_calls" }] })] },
];

// ---------- the recording fetch ----------
function makeFetch(def, log, abortHook) {
  let i = 0;
  return async (url, init) => {
    log.push({ url: String(url), method: init.method, headers: init.headers, body: init.body });
    const r = def.responses[Math.min(i++, def.responses.length - 1)];
    if (r.throws) {
      const e = r.throws.name === "TypeError"
        ? new TypeError(r.throws.message, { cause: new Error(r.throws.cause) }) : new Error(r.throws.message);
      if (r.throws.name !== "TypeError") e.name = r.throws.name;
      throw e;
    }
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
        if (r.errorAfterChunks !== undefined && n === r.errorAfterChunks) {
          const e = new Error(r.error.message); e.name = r.error.name; ctl.error(e); return;
        }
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
    const t = { description: d.description, inputSchema: jsonSchema(d.inputSchema) };
    if (d.strict !== undefined) t.strict = d.strict;
    if (d.needsApproval !== undefined) t.needsApproval = d.needsApproval;
    if (d.execute !== undefined) t.execute = async () => d.execute;
    if (d.executeError !== undefined) t.execute = async () => { throw new Error(d.executeError); };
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

// The aggregate promises of streamText never settle when the stream errored before its last
// step finished; a short race marks that state as "$pending".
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
  const provider = createOpenAICompatible({ ...PROVIDER, ...def.provider, fetch: makeFetch(def, log, abortHook) });
  const model = recordingModel(provider("mock-model"), rec);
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

// Cases whose bulky sections are printed; the others print parts, requests and provider parts.
const AGGREGATE = new Set(["text_basic", "reasoning_then_text", "tool_parallel_split", "tool_execute_and_approval",
  "error_chunk_mid_stream", "http_400_json", "abort_mid_stream", "body_stream_error", "include_request_body_false",
  "stream_ends_without_finish", "empty_stream"]);
const PROVIDER_CALL = new Set(["text_basic", "prompt_conversion", "settings_and_provider_options",
  "tool_choice_required_strict", "tool_choice_specific", "tool_choice_none", "tool_one", "gen_text",
  "gen_output_object_structured", "gen_output_object_json_mode"]);
// The headers of a request without call headers; requests that send exactly these omit them.
const DEFAULT_HEADERS = { authorization: "Bearer sk-test", "content-type": "application/json",
  "user-agent": `ai-sdk/openai-compatible/2.0.60 ai-sdk/provider-utils/4.0.39 runtime/bun/${Bun.version}`,
  "x-provider": "p1" };

// Any `body` or `requestBodyValues` that equals the first request body becomes "$body".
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
  const input = { mode, provider: { ...PROVIDER, ...def.provider }, call: def.call, responses: def.responses,
    abortAfterParts: def.abortAfterParts };
  const expect = await runCase(def, mode);
  console.log(`    (\n        "${def.name}",\n        ${rsRaw(JSON.stringify(input))},\n        ${rsRaw(JSON.stringify(expect))},\n    ),`);
}
