// What the MCP SDK 2.0.0 client transports the original uses (StreamableHTTPClientTransport,
// SSEClientTransport of @modelcontextprotocol/client) send to and accept from a server of my own
// on 127.0.0.1 (port assigned by the system). The transports are driven directly with the
// messages the adapter's handshake sends (initialize, notifications/initialized, tools/list,
// tools/call); the auth provider is a plain AuthProvider (token / onUnauthorized).
// Run: ./x js lanes/t22/sdk_http_probe.ts
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { StreamableHTTPClientTransport, SSEClientTransport } from "@modelcontextprotocol/client";

const out = (k: string, n: string, v: unknown) => console.log(`${k}\t${n}\t${JSON.stringify(v ?? null)}`);
const SKIP = new Set(["host", "connection", "user-agent", "accept-encoding", "accept-language", "sec-fetch-mode", "content-length"]);
type Handler = (req: IncomingMessage, body: string, res: ServerResponse) => void;
let handler: Handler = (_q, _b, res) => { res.writeHead(500); res.end(); };
const seen: unknown[] = [];
const server = createServer((req, res) => {
  let body = "";
  req.on("data", (c) => { body += c; });
  req.on("end", () => {
    const headers: Record<string, string> = {};
    for (const [k, v] of Object.entries(req.headers)) if (!SKIP.has(k)) headers[k] = String(v);
    seen.push({ method: req.method, url: req.url, headers, body });
    handler(req, body, res);
  });
});
await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
const port = (server.address() as { port: number }).port;
const base = `http://127.0.0.1:${port}`;
const mask = (v: unknown) => JSON.parse(JSON.stringify(v).split(base).join("BASE"));
const take = () => mask(seen.splice(0));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const json = (res: ServerResponse, status: number, value: unknown, extra: Record<string, string> = {}) => {
  res.writeHead(status, { "content-type": "application/json", ...extra });
  res.end(JSON.stringify(value));
};
const init = { jsonrpc: "2.0", id: 0, method: "initialize", params: { protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "polybius", version: "0.1.0" } } };
const initResult = { jsonrpc: "2.0", id: 0, result: { protocolVersion: "2025-11-25", capabilities: { tools: {} }, serverInfo: { name: "probe", version: "1" } } };
const list = { jsonrpc: "2.0", id: 1, method: "tools/list" };
const call = { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "echo", arguments: { text: "hi" } } };

// ---- A: streamable HTTP, JSON and event-stream answers, standalone stream, reconnect, close
{
  let gets = 0;
  handler = (req, body, res) => {
    if (req.method === "POST") {
      const msg = JSON.parse(body);
      if (msg.method === "initialize") return json(res, 200, initResult, { "mcp-session-id": "sess-1" });
      if (msg.method === "notifications/initialized") { res.writeHead(202); return res.end(); }
      if (msg.method === "tools/list") {
        res.writeHead(200, { "content-type": "text/event-stream" });
        res.write(`id: p1\ndata: ${JSON.stringify({ jsonrpc: "2.0", id: msg.id, result: { tools: [{ name: "echo", inputSchema: { type: "object" } }] } })}\n\n`);
        return res.end();
      }
      if (msg.method === "tools/call") return json(res, 200, { jsonrpc: "2.0", id: msg.id, result: { content: [{ type: "text", text: "hi" }] } });
    }
    if (req.method === "GET") {
      gets += 1;
      if (gets === 1) {
        res.writeHead(200, { "content-type": "text/event-stream" });
        res.write(`retry: 20\nid: e1\ndata: ${JSON.stringify({ jsonrpc: "2.0", method: "notifications/tools/list_changed" })}\n\n`);
        return res.end();
      }
      res.writeHead(405); return res.end();
    }
    if (req.method === "DELETE") { res.writeHead(200); return res.end(); }
    res.writeHead(500); res.end();
  };
  const t = new StreamableHTTPClientTransport(new URL(`${base}/mcp`), { requestInit: { headers: { "x-extra": "1" } } });
  const got: unknown[] = [];
  const errs: string[] = [];
  t.onmessage = (m) => got.push(m);
  t.onerror = (e) => errs.push(e.message);
  t.onclose = () => got.push("closed");
  await t.start();
  await t.send(init as never);
  out("A", "initialize", take());
  out("A", "session id", t.sessionId);
  t.setProtocolVersion("2025-11-25");
  await t.send({ jsonrpc: "2.0", method: "notifications/initialized" } as never);
  await sleep(150);
  out("A", "initialized + standalone + reconnect", take());
  await t.send(list as never);
  await sleep(50);
  out("A", "tools/list", take());
  await t.send(call as never);
  out("A", "tools/call", take());
  await t.terminateSession();
  out("A", "delete", take());
  out("A", "session after delete", t.sessionId ?? null);
  await t.close();
  out("A", "messages", got);
  out("A", "errors", errs);
}

// ---- B: 401 and the auth provider
{
  const run = async (name: string, answers: number[], provider: unknown, www?: string) => {
    let n = 0;
    handler = (_req, _body, res) => {
      const status = answers[Math.min(n, answers.length - 1)];
      n += 1;
      if (status === 401) {
        res.writeHead(401, www ? { "www-authenticate": www } : {});
        return res.end("nope");
      }
      if (status === 500) { res.writeHead(500, { "content-type": "text/plain" }); return res.end("boom"); }
      if (status === 299) { res.writeHead(200, { "content-type": "text/html" }); return res.end("<p>"); }
      return json(res, 200, initResult, { "mcp-session-id": "sess-b" });
    };
    const calls: string[] = [];
    const p = provider === undefined ? undefined : (provider as (c: string[]) => unknown)(calls);
    const t = new StreamableHTTPClientTransport(new URL(`${base}/mcp`), p ? { authProvider: p as never } : {});
    const errs: string[] = [];
    t.onerror = (e) => errs.push(e.message);
    await t.start();
    let result: unknown;
    try { await t.send(init as never); result = "ok"; } catch (e) { result = { error: (e as Error).message, name: (e as Error).constructor.name, code: (e as { code?: unknown }).code ?? null }; }
    out("B", `${name} result`, result);
    out("B", `${name} provider calls`, calls);
    out("B", `${name} requests`, take().map((r: { headers: Record<string, string> }) => r.headers.authorization ?? null));
    await t.close();
  };
  const www = 'Bearer resource_metadata="http://127.0.0.1:1/.well-known/oauth-protected-resource", scope="a b"';
  await run("refresh then ok", [401, 200], (calls: string[]) => {
    let tok = "tok-1";
    return { token: async () => { calls.push(`token ${tok}`); return tok; }, onUnauthorized: async (ctx: { response: Response; serverUrl: URL }) => { calls.push(`onUnauthorized ${ctx.response.status} ${ctx.serverUrl.href.split(String(port)).join("PORT")}`); tok = "tok-2"; } };
  }, www);
  await run("401 twice", [401, 401], (calls: string[]) => ({ token: async () => { calls.push("token"); return "t"; }, onUnauthorized: async () => { calls.push("onUnauthorized"); } }), www);
  await run("provider throws", [401], (calls: string[]) => ({ token: async () => { calls.push("token"); return undefined; }, onUnauthorized: async () => { calls.push("onUnauthorized"); throw new Error("needs interactive"); } }), www);
  await run("no onUnauthorized", [401], (calls: string[]) => ({ token: async () => { calls.push("token"); return undefined; } }), www);
  await run("no provider", [401], undefined, www);
  await run("500", [500], undefined);
  await run("bad content type", [299], undefined);
}

// ---- C: the SSE transport
{
  let stream: ServerResponse | undefined;
  handler = (req, body, res) => {
    if (req.method === "GET") {
      stream = res;
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.write("event: endpoint\ndata: /messages?sid=abc\n\n");
      return;
    }
    if (req.method === "POST") {
      res.writeHead(202); res.end("Accepted");
      const msg = JSON.parse(body);
      if (msg.id !== undefined) stream?.write(`data: ${JSON.stringify({ jsonrpc: "2.0", id: msg.id, result: msg.method === "initialize" ? initResult.result : { ok: true } })}\n\n`);
      return;
    }
    res.writeHead(500); res.end();
  };
  const t = new SSEClientTransport(new URL(`${base}/sse`), { requestInit: { headers: { "x-extra": "1" } } });
  const got: unknown[] = [];
  const errs: string[] = [];
  t.onmessage = (m) => got.push(m);
  t.onerror = (e) => errs.push(e.message);
  t.onclose = () => got.push("closed");
  await t.start();
  out("C", "start", take());
  await t.send(init as never);
  t.setProtocolVersion("2025-11-25");
  await t.send({ jsonrpc: "2.0", method: "notifications/initialized" } as never);
  await t.send(list as never);
  await sleep(50);
  out("C", "posts", take());
  await t.close();
  stream?.end();
  out("C", "messages", got);
  out("C", "errors", errs);
  // An endpoint of another origin.
  handler = (req, _b, res) => { res.writeHead(200, { "content-type": "text/event-stream" }); res.write("event: endpoint\ndata: http://127.0.0.2:1/x\n\n"); };
  const t2 = new SSEClientTransport(new URL(`${base}/sse`));
  try { await t2.start(); out("C", "foreign endpoint", "ok"); } catch (e) { out("C", "foreign endpoint", (e as Error).message); }
  take();
  // 401 on the stream without a provider.
  handler = (_q, _b, res) => { res.writeHead(401); res.end(); };
  const t3 = new SSEClientTransport(new URL(`${base}/sse`));
  try { await t3.start(); out("C", "401 start", "ok"); } catch (e) { out("C", "401 start", [(e as Error).message, (e as { code?: unknown }).code ?? null]); }
  take();
  await t3.close();
}
server.closeAllConnections?.();
server.close();
