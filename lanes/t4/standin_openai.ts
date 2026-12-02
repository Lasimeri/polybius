// Lane t4: a stand-in OpenAI-compatible server on 127.0.0.1 (never any other host). It answers
// GET */models with one model and POST */chat/completions (stream or not) with the text "ok",
// any other path with 404, and logs every request (method, path, headers with Authorization
// reduced to its scheme and length, and the body's shape: top-level keys and scalar values,
// message roles, tool names) as one JSON line per request to the file given as argv[2].
// It prints "port <n>" on stdout once listening. Started by lanes/t4/model_e2e_probe.ts.
import { appendFileSync } from "node:fs";

const logFile = process.argv[2];
if (!logFile) {
  console.log("usage: standin_openai.ts <log file>");
  process.exit(64);
}

const shapeOf = (body: unknown): unknown => {
  if (typeof body !== "object" || body === null) return body;
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(body as Record<string, unknown>)) {
    if (key === "messages" && Array.isArray(value)) {
      out.messages = value.map((m: { role?: string; content?: unknown }) => {
        const c = m.content;
        const len = typeof c === "string" ? c.length : Array.isArray(c) ? `parts:${c.length}` : typeof c;
        return `${m.role}:${len}`;
      });
    } else if (key === "tools" && Array.isArray(value)) {
      out.tools = value.map((t: { function?: { name?: string }; name?: string }) => t.function?.name ?? t.name);
    } else if (typeof value === "object" && value !== null) {
      out[key] = JSON.stringify(value).length > 300 ? `<object ${JSON.stringify(value).length}>` : value;
    } else if (typeof value === "string" && value.length > 200) {
      out[key] = `<string ${value.length}>`;
    } else {
      out[key] = value;
    }
  }
  return out;
};

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const url = new URL(request.url);
    const headers: Record<string, string> = {};
    request.headers.forEach((value, key) => {
      headers[key] = key === "authorization" ? `${value.split(" ")[0]} <len ${value.length}>` : value;
    });
    let body: unknown = undefined;
    const text = request.method === "POST" ? await request.text() : "";
    try {
      body = text ? JSON.parse(text) : undefined;
    } catch {
      body = `<unparsed ${text.length}>`;
    }
    appendFileSync(
      logFile,
      `${JSON.stringify({ method: request.method, path: url.pathname, query: url.search, headers, body: shapeOf(body) })}\n`,
    );
    if (request.method === "GET" && url.pathname.endsWith("/models")) {
      return Response.json({ object: "list", data: [{ id: "m1", object: "model", owned_by: "standin" }] });
    }
    if (request.method === "POST" && url.pathname.endsWith("/chat/completions")) {
      const stream = (body as { stream?: boolean } | undefined)?.stream === true;
      const base = { id: "chatcmpl-standin", created: 1, model: "m1" };
      if (!stream) {
        return Response.json({
          ...base,
          object: "chat.completion",
          choices: [{ index: 0, message: { role: "assistant", content: "ok" }, finish_reason: "stop" }],
          usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 },
        });
      }
      const chunk = (choice: unknown, extra: Record<string, unknown> = {}) =>
        `data: ${JSON.stringify({ ...base, object: "chat.completion.chunk", choices: [choice], ...extra })}\n\n`;
      const sse =
        chunk({ index: 0, delta: { role: "assistant", content: "ok" }, finish_reason: null }) +
        chunk({ index: 0, delta: {}, finish_reason: "stop" }, {
          usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 },
        }) +
        "data: [DONE]\n\n";
      return new Response(sse, { headers: { "content-type": "text/event-stream" } });
    }
    return new Response("not found", { status: 404 });
  },
});
console.log(`port ${server.port}`);
