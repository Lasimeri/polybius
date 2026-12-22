// Differential probe for the OpenAI responses provider of zc-aisdk (lane m1): runs the real AI SDK
// (ai 6.0.193 + @ai-sdk/openai 3.0.65, top-level provider-utils 4.0.27) without network. A copy of
// probe_compat.mjs with `createOpenAI(...).responses`: every case is defined here once (input
// JSON); the probe runs it through a recording fetch with canned responses and prints Rust table
// rows `("name", r#"input"#, r#"expect"#),` that crates/zc-aisdk/tests/openai_responses.rs
// replays through the fetch seam.
//
// Run: HOME=$PWD/lanes/m1/scratch/home ./x js lanes/m1/probe_openai_responses.mjs [stream|generate] [filter]
import { streamText, generateText, jsonSchema, tool, Output } from "ai";
import { createOpenAI } from "@ai-sdk/openai";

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
const SSE_HEADERS = { "content-type": "text/event-stream", "x-request-id": "req-1" };
const JSON_HEADERS = { "content-type": "application/json", "x-request-id": "req-1" };
const ok = (body, split = 7, extra = {}) => ({ status: 200, statusText: "OK", headers: SSE_HEADERS, body, split, ...extra });
const okJson = (obj) => ({ status: 200, statusText: "OK", headers: JSON_HEADERS, body: JSON.stringify(obj), split: 0 });

const USAGE = { input_tokens: 10, output_tokens: 3, total_tokens: 13 };
const CREATED = { type: "response.created", sequence_number: 0,
  response: { id: "resp_1", object: "response", created_at: 1700000000, model: "gpt-test-0613", status: "in_progress" } };
const MSG_ADDED = (id, index = 0) => ({ type: "response.output_item.added", output_index: index,
  item: { type: "message", id, status: "in_progress", role: "assistant", content: [] } });
const TEXT_DELTA = (id, delta, index = 0) => ({ type: "response.output_text.delta", item_id: id, output_index: index,
  content_index: 0, delta, logprobs: [] });
const MSG_DONE = (id, text, index = 0) => ({ type: "response.output_item.done", output_index: index,
  item: { type: "message", id, status: "completed", role: "assistant",
    content: [{ type: "output_text", text, annotations: [] }] } });
const COMPLETED = (usage = USAGE, extra = {}) => ({ type: "response.completed",
  response: { id: "resp_1", status: "completed", usage, ...extra } });
const FN_ADDED = (id, call, name, index) => ({ type: "response.output_item.added", output_index: index,
  item: { type: "function_call", id, call_id: call, name, arguments: "", status: "in_progress" } });
const FN_DELTA = (id, delta, index) => ({ type: "response.function_call_arguments.delta", item_id: id,
  output_index: index, delta });
const FN_DONE = (id, call, name, args, index) => ({ type: "response.output_item.done", output_index: index,
  item: { type: "function_call", id, call_id: call, name, arguments: args, status: "completed" } });
const TEXT_OK = ok(sse(CREATED, MSG_ADDED("msg_1"), TEXT_DELTA("msg_1", "ok"), MSG_DONE("msg_1", "ok"), COMPLETED()));

const PROVIDER = { baseURL: "http://127.0.0.1:9/v1", apiKey: "test-key", headers: { "X-Provider": "p1" } };
const HI = [{ role: "user", content: "Hi" }];
const WEATHER = { get_weather: { description: "Get the weather", inputSchema: { type: "object",
  properties: { city: { type: "string" } }, required: ["city"], additionalProperties: false } } };
const FS_TOOLS = {
  read: { description: "Read a file", inputSchema: { type: "object", properties: { path: { type: "string" } } } },
  write: { description: "Write", inputSchema: { type: "object", properties: { x: { type: "number" } } } },
};

const STREAM_CASES = [
  { name: "text_basic", call: { messages: HI }, responses: [ok(sse(CREATED, MSG_ADDED("msg_1"),
    TEXT_DELTA("msg_1", "Hel"), TEXT_DELTA("msg_1", "lo w\u00f6rld"), MSG_DONE("msg_1", "Hello w\u00f6rld"),
    COMPLETED()), 7)] },
  { name: "reasoning_summary_store_false", model: "gpt-5", call: { messages: HI,
    providerOptions: { openai: { store: false, reasoningEffort: "high", reasoningSummary: "auto" } } },
    responses: [ok(sse(CREATED,
      { type: "response.output_item.added", output_index: 0,
        item: { type: "reasoning", id: "rs_1", encrypted_content: "enc-1", summary: [] } },
      { type: "response.reasoning_summary_part.added", item_id: "rs_1", output_index: 0, summary_index: 0,
        part: { type: "summary_text", text: "" } },
      { type: "response.reasoning_summary_text.delta", item_id: "rs_1", output_index: 0, summary_index: 0, delta: "Plan" },
      { type: "response.reasoning_summary_part.done", item_id: "rs_1", output_index: 0, summary_index: 0,
        part: { type: "summary_text", text: "Plan" } },
      { type: "response.reasoning_summary_part.added", item_id: "rs_1", output_index: 0, summary_index: 1,
        part: { type: "summary_text", text: "" } },
      { type: "response.reasoning_summary_text.delta", item_id: "rs_1", output_index: 0, summary_index: 1, delta: "Then" },
      { type: "response.reasoning_summary_part.done", item_id: "rs_1", output_index: 0, summary_index: 1,
        part: { type: "summary_text", text: "Then" } },
      { type: "response.output_item.done", output_index: 0,
        item: { type: "reasoning", id: "rs_1", encrypted_content: "enc-final", summary: [] } },
      MSG_ADDED("msg_2", 1), TEXT_DELTA("msg_2", "Answer", 1), MSG_DONE("msg_2", "Answer", 1),
      COMPLETED({ input_tokens: 20, input_tokens_details: { cached_tokens: 4 }, output_tokens: 9,
        output_tokens_details: { reasoning_tokens: 6 }, total_tokens: 29 })), 13)] },
  { name: "reasoning_summary_store_true", model: "o4-mini", call: { messages: HI,
    providerOptions: { openai: { reasoningSummary: "detailed" } } },
    responses: [ok(sse(CREATED,
      { type: "response.output_item.added", output_index: 0, item: { type: "reasoning", id: "rs_2", summary: [] } },
      { type: "response.reasoning_summary_text.delta", item_id: "rs_2", output_index: 0, summary_index: 0, delta: "A" },
      { type: "response.reasoning_summary_part.done", item_id: "rs_2", output_index: 0, summary_index: 0,
        part: { type: "summary_text", text: "A" } },
      { type: "response.output_item.done", output_index: 0, item: { type: "reasoning", id: "rs_2", summary: [] } },
      COMPLETED()), 40)] },
  { name: "tool_one", call: { messages: HI, tools: WEATHER }, responses: [ok(sse(CREATED,
    FN_ADDED("fc_1", "call_1", "get_weather", 0), FN_DELTA("fc_1", "{\"city\":", 0), FN_DELTA("fc_1", "\"Paris\"}", 0),
    FN_DONE("fc_1", "call_1", "get_weather", "{\"city\":\"Paris\"}", 0), COMPLETED()), 9)] },
  { name: "tool_parallel", call: { messages: HI, tools: FS_TOOLS }, responses: [ok(sse(CREATED,
    MSG_ADDED("msg_1"), TEXT_DELTA("msg_1", "Let me check."), MSG_DONE("msg_1", "Let me check."),
    FN_ADDED("fc_a", "call_a", "read", 1), FN_DELTA("fc_a", "{\"path\":\"a\"}", 1),
    FN_ADDED("fc_b", "call_b", "write", 2), FN_DELTA("fc_b", "{\"x\":1}", 2),
    FN_DONE("fc_a", "call_a", "read", "{\"path\":\"a\"}", 1), FN_DONE("fc_b", "call_b", "write", "{\"x\":1}", 2),
    COMPLETED()), 11)] },
  { name: "incomplete_max_tokens", call: { messages: HI }, responses: [ok(sse(CREATED, MSG_ADDED("msg_1"),
    TEXT_DELTA("msg_1", "x"), MSG_DONE("msg_1", "x"),
    { type: "response.incomplete", response: { id: "resp_1", incomplete_details: { reason: "max_output_tokens" },
      usage: USAGE, service_tier: "default" } }), 40)] },
  { name: "response_failed", call: { messages: HI }, responses: [ok(sse(CREATED,
    { type: "response.failed", response: { id: "resp_1", error: { code: "server_error", message: "boom" },
      incomplete_details: null, usage: null } }), 40)] },
  { name: "error_event_mid_stream", call: { messages: HI }, responses: [ok(sse(CREATED, MSG_ADDED("msg_1"),
    TEXT_DELTA("msg_1", "a"),
    { type: "error", sequence_number: 4, error: { type: "server_error", code: "server_error", message: "Overloaded", param: null } },
    COMPLETED()), 17)] },
  { name: "unknown_chunk_and_malformed", call: { messages: HI }, responses: [ok(sse(CREATED,
    { type: "response.in_progress", response: { id: "resp_1" } }, "{not json}", MSG_ADDED("msg_1"),
    TEXT_DELTA("msg_1", "a"), MSG_DONE("msg_1", "a"), COMPLETED()), 40)] },
  { name: "http_400_error", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 400, statusText: "Bad Request",
    headers: JSON_HEADERS, body: JSON.stringify({ error: { message: "Invalid input", type: "invalid_request_error",
      param: "input", code: "invalid_value" } }), split: 0 }] },
  { name: "raw_chunks", call: { messages: HI, includeRawChunks: true }, responses: [ok(sse(CREATED, MSG_ADDED("msg_1"),
    TEXT_DELTA("msg_1", "r"), MSG_DONE("msg_1", "r"), COMPLETED()), 40)] },
  { name: "prompt_conversion", call: {
    system: "System prompt",
    messages: [
      { role: "user", content: [
        { type: "text", text: "look" },
        { type: "image", image: "iVBORw0KGgoAAAANSUhEUg==", mediaType: "image/png", providerOptions: { openai: { imageDetail: "low" } } },
        { type: "file", data: "JVBERi0xLjQ=", mediaType: "application/pdf", filename: "spec.pdf" },
        { type: "file", data: "JVBERi0xLjQ=", mediaType: "application/pdf" },
        { type: "file", data: "file-abc123", mediaType: "application/pdf" },
      ] },
      { role: "assistant", content: [
        { type: "reasoning", text: "thinking", providerOptions: { openai: { itemId: "rs_9", reasoningEncryptedContent: "enc" } } },
        { type: "text", text: "stored answer", providerOptions: { openai: { itemId: "msg_9" } } },
        { type: "text", text: "fresh answer" },
        { type: "tool-call", toolCallId: "call_1", toolName: "get_weather", input: { city: "Paris" } },
        { type: "tool-call", toolCallId: "call_2", toolName: "get_weather", input: { city: "Rome" } },
        { type: "tool-call", toolCallId: "call_3", toolName: "get_weather", input: { city: "Oslo" } },
        { type: "reasoning", text: "unsigned" },
      ] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_1", toolName: "get_weather", output: { type: "text", value: "sunny" } },
        { type: "tool-result", toolCallId: "call_2", toolName: "get_weather", output: { type: "json", value: { t: 21.5 } } },
        { type: "tool-result", toolCallId: "call_3", toolName: "get_weather", output: { type: "content", value: [
          { type: "text", text: "see image" }, { type: "image-data", data: "iVBORw0KGgo=", mediaType: "image/png" },
          { type: "file-data", data: "JVBERi0=", mediaType: "application/pdf", filename: "r.pdf" }] } },
      ] },
      { role: "assistant", content: [{ type: "tool-call", toolCallId: "call_4", toolName: "get_weather", input: {} }] },
      { role: "tool", content: [
        { type: "tool-result", toolCallId: "call_4", toolName: "get_weather", output: { type: "error-text", value: "boom" } },
      ] },
      { role: "user", content: "next" },
    ],
  }, responses: [TEXT_OK] },
  { name: "store_false_previous_response", model: "gpt-5", call: { messages: [
      { role: "user", content: "q" },
      { role: "assistant", content: [
        { type: "reasoning", text: "first", providerOptions: { openai: { itemId: "rs_1", reasoningEncryptedContent: "e1" } } },
        { type: "reasoning", text: "second", providerOptions: { openai: { itemId: "rs_1", reasoningEncryptedContent: "e2" } } },
        { type: "reasoning", text: "orphan", providerOptions: { openai: { reasoningEncryptedContent: "e3" } } },
        { type: "text", text: "a", providerOptions: { openai: { itemId: "msg_1" } } },
      ] },
      { role: "user", content: "again" }],
    providerOptions: { openai: { store: false, previousResponseId: "resp_prev", user: "u-1", parallelToolCalls: false,
      instructions: "be brief", metadata: { k: "v" }, promptCacheKey: "pck", truncation: "auto", textVerbosity: "low",
      reasoningEffort: "low", serviceTier: "flex", safetyIdentifier: "sid", maxToolCalls: 3 } } },
    responses: [TEXT_OK] },
  { name: "settings_warnings", call: { messages: HI, maxOutputTokens: 512, temperature: 0.5, topP: 0.9, topK: 40,
    presencePenalty: 0.1, frequencyPenalty: -0.2, stopSequences: ["END"], seed: 7,
    headers: { "User-Agent": "ZCode/0.17.0", "X-Session": "s1" },
    providerOptions: { openai: { reasoningEffort: "high", serviceTier: "priority", conversation: "conv_1",
      previousResponseId: "resp_x" } } }, responses: [TEXT_OK] },
  { name: "reasoning_model_drops_sampling", model: "o3-mini", call: { messages: [{ role: "system", content: "sys" },
    ...HI], temperature: 0.5, topP: 0.9, allowSystemInMessages: true }, responses: [TEXT_OK] },
  { name: "tool_choice_required_strict", call: { messages: HI, toolChoice: "required",
    tools: { get_weather: { ...WEATHER.get_weather, strict: true } } }, responses: [TEXT_OK] },
  { name: "tool_choice_specific", call: { messages: HI, toolChoice: { type: "tool", toolName: "read" }, tools: FS_TOOLS },
    responses: [TEXT_OK] },
  { name: "tool_choice_none", call: { messages: HI, toolChoice: "none", tools: FS_TOOLS }, responses: [TEXT_OK] },
];

const RESP = (output, extra = {}) => ({ id: "resp_9", object: "response", created_at: 1700000001, model: "gpt-test-0613",
  status: "completed", output, usage: { input_tokens: 5, output_tokens: 2, total_tokens: 7 }, ...extra });
const GEN_CASES = [
  { name: "gen_text", call: { messages: HI }, responses: [okJson(RESP([{ type: "message", id: "msg_9", role: "assistant",
    status: "completed", content: [{ type: "output_text", text: "Hello!", annotations: [] }] }]))] },
  { name: "gen_reasoning_tools", model: "gpt-5", call: { messages: HI, tools: FS_TOOLS }, responses: [okJson(RESP([
    { type: "reasoning", id: "rs_9", encrypted_content: "enc-9", summary: [{ type: "summary_text", text: "need files" }] },
    { type: "reasoning", id: "rs_10", summary: [] },
    { type: "function_call", id: "fc_r", call_id: "call_r", name: "read", arguments: "{\"path\":\"a\"}", status: "completed" },
    { type: "function_call", id: "fc_w", call_id: "call_w", name: "write", arguments: "{\"x\":2}", status: "completed" }],
    { usage: { input_tokens: 50, input_tokens_details: { cached_tokens: 30 }, output_tokens: 20,
      output_tokens_details: { reasoning_tokens: 5 }, total_tokens: 70 }, service_tier: "default" }))] },
  { name: "gen_body_error", call: { messages: HI }, responses: [okJson(RESP([], { error: { message: "Bad thing",
    type: "server_error", param: null, code: "server_error" } }))] },
  { name: "gen_http_429", call: { messages: HI, maxRetries: 0 }, responses: [{ status: 429, statusText: "Too Many Requests",
    headers: JSON_HEADERS, body: JSON.stringify({ error: { message: "Rate limited", type: "rate_limit", code: "rate_limit_exceeded" } }),
    split: 0 }] },
  { name: "gen_output_json_schema", call: { messages: HI,
    output: { schema: { type: "object", properties: { a: { type: "number" } }, required: ["a"] } } },
    responses: [okJson(RESP([{ type: "message", id: "msg_9", role: "assistant", status: "completed",
      content: [{ type: "output_text", text: "{\"a\":1}", annotations: [] }] }]))] },
  { name: "gen_incomplete", call: { messages: HI }, responses: [okJson(RESP([{ type: "message", id: "msg_9",
    role: "assistant", status: "incomplete", content: [{ type: "output_text", text: "par", annotations: [] }] }],
    { status: "incomplete", incomplete_details: { reason: "max_output_tokens" } }))] },
];

// ---------- the recording fetch ----------
function makeFetch(def, log) {
  let i = 0;
  return async (url, init) => {
    log.push({ url: String(url), method: init.method, headers: init.headers, body: init.body });
    const r = def.responses[Math.min(i++, def.responses.length - 1)];
    const bytes = enc.encode(r.body);
    const chunks = [];
    if (r.split > 0) for (let p = 0; p < bytes.length; p += r.split) chunks.push(bytes.slice(p, p + r.split));
    else if (bytes.length > 0) chunks.push(bytes);
    let n = 0;
    const stream = new ReadableStream({
      async pull(ctl) {
        if (n < chunks.length) { ctl.enqueue(chunks[n++]); return; }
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
  const rec = {};
  const provider = createOpenAI({ ...PROVIDER, fetch: makeFetch(def, log) });
  const model = recordingModel(provider.responses(def.model ?? "gpt-test"), rec);
  let n = 0;
  const call = { ...def.call };
  const options = { model, ...call, tools: buildTools(call.tools),
    output: call.output ? Output.object({ schema: jsonSchema(call.output.schema) }) : undefined,
    _internal: { generateId: () => `id-${n++}` }, onError: () => {} };
  const expect = {};
  if (mode === "stream") {
    const result = streamText(options);
    const parts = [];
    try {
      for await (const part of result.fullStream) parts.push(ser(part));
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

const AGGREGATE = new Set(["text_basic", "reasoning_summary_store_false", "tool_parallel", "error_event_mid_stream",
  "http_400_error", "response_failed"]);
const PROVIDER_CALL = new Set(["text_basic", "prompt_conversion", "tool_one", "gen_text", "gen_output_json_schema"]);
const DEFAULT_HEADERS = { authorization: "Bearer test-key", "content-type": "application/json",
  "user-agent": `ai-sdk/openai/3.0.65 ai-sdk/provider-utils/4.0.27 runtime/bun/${Bun.version}`, "x-provider": "p1" };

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
  if (filter && def.name !== filter) continue;
  const input = { mode, model: def.model ?? "gpt-test", provider: PROVIDER, call: def.call, responses: def.responses };
  const expect = await runCase(def, mode);
  console.log(`    (\n        "${def.name}",\n        ${rsRaw(JSON.stringify(input))},\n        ${rsRaw(JSON.stringify(expect))},\n    ),`);
}
