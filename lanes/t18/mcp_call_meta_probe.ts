// Lane t18 run 16, item 4: what the original tells an MCP server with a tool call. The assembled
// application with its real MCP adapter and two servers of this probe: `near` (stdio, a sh
// script that logs every line it reads) and `far` (http on 127.0.0.1, which logs method,
// headers and body). The runtime configuration is the terminal interface's
// (cli/src/tui-prompt-handler.ts: modelStreaming on, the working directory). The scripted model
// calls near's echo, then far's echo, then answers.
// Written to mcp_call_meta_probe.out: RAW lines byte for byte as the servers got them, then the
// same tools/call requests with ids masked.
// Run: HOME=$PWD/lanes/t18/scratch/home ./x js --preload ./lanes/t3/sea_stub.ts lanes/t18/mcp_call_meta_probe.ts
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const scratch = `${process.cwd()}/lanes/t18/scratch/`;
if (!(process.env.HOME ?? "").startsWith(scratch) || !homedir().startsWith(scratch)) throw new Error("HOME must be under lanes/t18/scratch");
const { createRegistryBackedTestApp } = await import(`${R}/bootstrap/tests/helpers/registry-backed-test-app.ts`);
const { createSessionId } = await import(`${R}/bootstrap/node_modules/@zcode/contracts/src/index.ts`);
type Any = any;
// One directory, reused by every run; the record writes it SCRATCH.
const base = `${process.cwd().replace(/\/Rust-Port$/, "")}/target/t18/probe-scratch/mcp-meta`;
const project = `${base}/project`;
mkdirSync(project, { recursive: true });
const log = `${base}/near.log`;
writeFileSync(log, "");
const script = `${base}/near.sh`;
writeFileSync(script, `while IFS= read -r line; do
  printf '%s\\n' "$line" >> '${log}'
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\\([0-9][0-9]*\\)[,}].*/\\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\\([^"]*\\)".*/\\1/p')
  result() { printf '%s\\n' '{"jsonrpc":"2.0","id":'"$id"',"result":'"$1"'}'; }
  case "$method" in
    initialize) result '{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"near","version":"1"}}' ;;
    tools/list) result '{"tools":[{"name":"echo","description":"Echo","inputSchema":{"type":"object"}}]}' ;;
    tools/call) result '{"content":[{"type":"text","text":"NEAR-MARK"}]}' ;;
    ping) result '{}' ;;
    *) [ -n "$id" ] && printf '%s\\n' '{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32601,"message":"Method not found"}}' ;;
  esac
done
`);
const far: string[] = [];
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  async fetch(request: Request) {
    const body = await request.text();
    const headers = [...request.headers].map(([name, value]) => `${name}: ${value}`).join(" | ");
    far.push(`${request.method} ${new URL(request.url).pathname}\t${headers}\t${body}`);
    if (request.method !== "POST") return new Response("", { status: 405 });
    const message = JSON.parse(body);
    if (message.id === undefined) return new Response("", { status: 202 });
    const results: Record<string, Any> = {
      initialize: { protocolVersion: "2025-11-25", capabilities: { tools: {} }, serverInfo: { name: "far", version: "1" } },
      "tools/list": { tools: [{ name: "echo", description: "Echo", inputSchema: { type: "object" } }] },
      "tools/call": { content: [{ type: "text", text: "FAR-MARK" }] },
    };
    const result = results[message.method];
    return Response.json(result ? { jsonrpc: "2.0", id: message.id, result } : { jsonrpc: "2.0", id: message.id, error: { code: -32601, message: "Method not found" } });
  },
});
const port = String(server.port);
const usage = { inputTokens: 1, outputTokens: 1, totalTokens: 2 };
let request = 0;
let tools: string[] = [];
async function* streamText(req: Any) {
  tools = (req.tools ?? []).map((tool: Any) => tool.name).filter((name: string) => name.startsWith("mcp__"));
  const at = ++request;
  yield { type: "start" };
  // The first response calls `near`; the second calls `far` and then `near` again.
  if (at <= 2) yield { type: "tool_call", toolCall: { id: `call_${at}`, name: at === 1 ? "mcp__near__echo" : "mcp__far__echo", input: { text: "hi" } } };
  if (at === 2) yield { type: "tool_call", toolCall: { id: "call_3", name: "mcp__near__echo", input: { text: "again" } } };
  if (at > 2) {
    yield { id: "t", type: "text_start" };
    yield { id: "t", text: "Done.", type: "text_delta" };
    yield { id: "t", type: "text_end" };
  }
  yield { finishReason: at <= 2 ? "tool-calls" : "stop", type: "finish", usage };
}
const allow = { requestPermission: async () => ({ decision: "allow", resolvedAt: new Date() }) };
const app = await createRegistryBackedTestApp({
  skipUserConfig: true, env: {}, permissionBroker: allow,
  modelExecutor: { generateText: async () => { throw new Error("unused"); }, streamText } as never,
  runtimeConfig: {
    workingDirectory: project, modelStreaming: "on",
    mcp: { enabled: true, servers: {
      near: { type: "stdio", command: "sh", args: [script], timeoutMs: 5000 },
      far: { type: "http", url: `http://127.0.0.1:${server.port}/mcp`, timeoutMs: 5000 },
    } },
  },
  sessionId: createSessionId(`mcp-meta-${Date.now()}`),
} as never);
const result = await app.submitPrompt("Call both.", allow).catch((error: Error) => ({ response: String(error) }));
await (app as Any).close?.();
server.stop(true);
const near = existsSync(log) ? readFileSync(log, "utf8").trimEnd().split("\n") : [];
// Every id becomes a numbered alias in the order of its first appearance.
const aliases = new Map<string, string>();
const alias = (kind: string, id: string) => {
  if (!aliases.has(id)) aliases.set(id, `${kind}-${[...aliases.values()].filter((name) => name.startsWith(kind)).length + 1}`);
  return aliases.get(id) as string;
};
const plain = (text: string) => text.replaceAll(base, "SCRATCH").replaceAll(`127.0.0.1:${port}`, "127.0.0.1:<port>")
  .replace(/"(trace_id|span_id|parent_span_id|session_id|turn_id)":"([^"]+)"/g, (_, field, id) => `"${field}":"${alias(field.replace("_id", "").replace("parent_", "").toUpperCase(), id)}"`);
const lines = [`RESULT\t${JSON.stringify({ response: (result as Any).response, tools, requests: request, workspace: plain(project) })}`];
for (const line of near) lines.push(`RAW near\t${plain(line)}`);
for (const line of far) lines.push(`RAW far\t${plain(line)}`);
// SPANS: per call [server, text, trace, span, parent span], the parents in the order near 1, far, near 2.
const calls: [string, string][] = [
  ...near.filter((text) => text.includes('"tools/call"')).map((text): [string, string] => ["near", text]),
  ...far.filter((text) => text.includes('"tools/call"')).map((text): [string, string] => ["far", text.split("\t").pop() as string]),
];
calls.splice(1, 0, calls.pop() as [string, string]);
const parents = new Map<string, string>();
lines.push(`SPANS\t${JSON.stringify(calls.map(([server, text]) => {
  const params = JSON.parse(text).params;
  const parent = params._meta.parent_span_id;
  if (!parents.has(parent)) parents.set(parent, `PARENT-${parents.size + 1}`);
  return [server, params.arguments.text, parents.get(parent)];
}))}`);
const spans = calls.map(([, text]) => JSON.parse(text).params._meta);
lines.push(`DISTINCT\t${JSON.stringify({ calls: calls.length, traces: new Set(spans.map((m: Any) => m.trace_id)).size, turns: new Set(spans.map((m: Any) => m.turn_id)).size, spans: new Set(spans.map((m: Any) => m.span_id)).size })}`);
const mask = (text: string) => text.replaceAll(project, "<workspace>").replaceAll(`127.0.0.1:${port}`, "127.0.0.1:<port>")
  .replace(/sess_[A-Za-z0-9_-]+/g, "<session>").replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f-]{22}/g, "<uuid>").replace(/"span_id":"[^"]+"/g, '"span_id":"<span>"').replace(/"parent_span_id":"[^"]+"/g, '"parent_span_id":"<span>"');
for (const line of near.filter((text) => text.includes('"tools/call"'))) lines.push(`CALL near\t${mask(line)}`);
for (const line of far.filter((text) => text.includes('"tools/call"'))) lines.push(`CALL far\t${mask(line)}`);
writeFileSync(`${process.cwd()}/lanes/t18/mcp_call_meta_probe.out`, `${lines.join("\n")}\n`);
console.log(`mcp_call_meta_probe: ${lines.length} lines, near ${near.length}, far ${far.length}`);
process.exit(0);
