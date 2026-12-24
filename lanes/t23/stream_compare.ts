// Lane t23 run 2: the event stream of `-p ... --output-format stream-json`, the ORIGINAL and the
// built `polybius` through the same scenarios against one scripted server on 127.0.0.1. Every
// line of both is parsed, the noise of a run masked, and every key path (and key order) that
// differs is named. The original's lines are recorded (stream_compare.out: one JSON array
// [scenario, line number, line]).
// Run: ./x js lanes/t23/stream_compare.ts [scenario]   (after ZC_LANE=t23 ./x build -p polybius)
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
const here = `${process.cwd()}/lanes/t23`;
const scratch = "/path/to/polybius-dev/target/t23/probe-scratch/stream-compare";
if (here !== "/path/to/polybius-dev/Rust-Port/lanes/t23") throw new Error("run from Rust-Port");
const CLI = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/cli/src/main.ts";
const PROGRAM = "/path/to/polybius-dev/target/t23/debug/polybius";
const ORIGINAL = "." + "zcod" + "ium";
const ROOT = "." + "polybius";

const chunk = (delta: Record<string, unknown>, finish: string | null) => ({ id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [{ index: 0, delta, finish_reason: finish }] });
const usage = { id: "c", object: "chat.completion.chunk", created: 1, model: "m", choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12, prompt_tokens_details: { cached_tokens: 4 }, completion_tokens_details: { reasoning_tokens: 1 } } };
const stream = (chunks: unknown[]) => new Response([...chunks, usage].map((c) => `data: ${JSON.stringify(c)}\n\n`).join("") + "data: [DONE]\n\n", { headers: { "content-type": "text/event-stream" } });
const text = (t: string) => stream([chunk({ role: "assistant", content: t }, null), chunk({}, "stop")]);
const call = (name: string, args: string[]) => stream([
  chunk({ role: "assistant", reasoning_content: "think" }, null),
  chunk({ tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name, arguments: args[0] } }] }, null),
  ...args.slice(1).map((part) => chunk({ tool_calls: [{ index: 0, function: { arguments: part } }] }, null)),
  chunk({}, "tool_calls"),
]);
let project = "";
let failures = 0;
const error = (status: number, message: string) => new Response(JSON.stringify({ error: { message } }), { status, headers: { "content-type": "application/json" } });
const server = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(req) {
  if (req.method === "GET") return Response.json({ object: "list", data: [{ id: "m", object: "model" }] });
  const body = (await req.json()) as { messages: { role: string; content: unknown }[]; tools?: unknown[] };
  if (!body.tools?.length) return text("Title");
  writeFileSync(`${project}/../request.json`, JSON.stringify(body)); // for request_diff.ts
  const all = JSON.stringify(body.messages);
  if (body.messages.at(-1)?.role === "tool") return text("Done.");
  if (all.includes("RETRYONCE") && failures++ === 0) return error(500, "once");
  if (all.includes("BADREQUEST")) return error(400, "bad request");
  const http = /HTTP(\d{3})(FULL|MESSAGE|NONE)/.exec(all);
  if (http) {
    const status = Number(http[1]);
    const details = http[2] === "FULL" ? { message: `scripted ${status}`, type: "scripted_type", code: "scripted_code" } : { message: "scripted text" };
    return new Response(http[2] === "NONE" ? null : JSON.stringify({ error: details }), { status, headers: { "content-type": "application/json", "retry-after": "0" } });
  }
  if (all.includes("SLOWREADFILE")) {
    // The finish chunk 150 ms after the call: the burst of READFILE is one order of two.
    const lines = (chunks: unknown[]) => new TextEncoder().encode(chunks.map((c) => `data: ${JSON.stringify(c)}\n\n`).join(""));
    const args = JSON.stringify({ file_path: `${project}/note.txt` });
    return new Response(new ReadableStream({ async start(c) {
      c.enqueue(lines([chunk({ role: "assistant", tool_calls: [{ index: 0, id: "call_1", type: "function", function: { name: "Read", arguments: args } }] }, null)]));
      await Bun.sleep(150);
      c.enqueue(lines([chunk({}, "tool_calls"), usage]));
      c.enqueue(new TextEncoder().encode("data: [DONE]\n\n"));
      c.close();
    } }), { headers: { "content-type": "text/event-stream" } });
  }
  if (all.includes("READFILE")) return call("Read", ["{\"file_path\":", `${JSON.stringify(`${project}/note.txt`)}}`]);
  if (all.includes("WRITEFILE")) return call("Write", [JSON.stringify({ file_path: `${project}/new.txt`, content: "x" })]);
  if (all.includes("REASON")) return stream([chunk({ role: "assistant", reasoning_content: "think" }, null), chunk({ content: "Reasoned." }, null), chunk({}, "stop")]);
  return text("Plain.");
} });

const run = async (program: "original" | "polybius", name: string, argv: string[]) => {
  failures = 0;
  const dir = `${scratch}/${program}-${name}`; // one home per case, reused by every run
  const root = program === "original" ? ORIGINAL : ROOT;
  project = `${dir}/project`;
  for (const path of [`${project}/.git`, `${dir}/home/${root}/cli`, `${dir}/temporary`]) mkdirSync(path, { recursive: true });
  // The first start keeps the server's address here: a later run has another port.
  const imported = `${dir}/home/${root}/v2/provider_config.json`;
  if (existsSync(imported)) writeFileSync(imported, readFileSync(imported, "utf8").replace(/127\.0\.0\.1:\d+/g, `127.0.0.1:${server.port}`));
  writeFileSync(`${project}/note.txt`, "hello from note\n");
  if (program === "original") writeFileSync(`${dir}/home/${root}/${root}-root.json`, JSON.stringify({ product: "dev.zcodium.app", schemaVersion: 1, createdBy: "cli", createdAt: "2026-12-22T00:00:00.000Z", firstSeenVersion: "0.0.0-dev" }));
  writeFileSync(`${dir}/home/${root}/cli/config.json`, JSON.stringify({ provider: { local: { kind: "openai-compatible", options: { baseURL: `http://127.0.0.1:${server.port}/v1`, apiKey: "k-test" }, models: { m: {} } } }, model: "local/m" }));
  const env = { PATH: process.env.PATH ?? "", HOME: `${dir}/home`, TMPDIR: `${dir}/temporary`, XKSM_HOME: `${dir}/home/xksm`, NO_COLOR: "1", LD_PRELOAD: process.env.LD_PRELOAD ?? "", ZCODE_NETJAIL_HOSTS: "localhost", NODE_PATH: process.env.NODE_PATH ?? "", ZCODE_CREDENTIAL_SECRET: "probe-placeholder", ZCODE_MODEL_RETRY_BASE_DELAY_MS: "20" };
  const command = program === "original" ? ["bun", "--preload", `${process.cwd()}/lanes/t3/sea_stub.ts`, CLI] : [PROGRAM];
  const child = Bun.spawn([...command, ...argv.map((arg) => arg.replace("<project>", project)), "--output-format", "stream-json"], { cwd: project, env, stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  const timer = setTimeout(() => child.kill("SIGKILL"), 60_000);
  const [out] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
  await child.exited;
  clearTimeout(timer);
  const masked = out.replaceAll(dir, "<dir>").replaceAll(ORIGINAL, ROOT)
    .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>").replace(/msg_[0-9a-z]+_/g, "msg_").replace(/127\.0\.0\.1:\d+/g, "127.0.0.1:<port>")
    .replace(/"(spanId|parentSpanId|operationId)":"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{2}"/g, "\"$1\":\"<span>\"").replace(/\b1[78]\d{11}(\.\d+)?\b/g, "0")
    .replace(/"(durationMs|duration|totalDurationMs|elapsedMs|queuedMs|timeToFirst[A-Za-z]+Ms)":\d+(\.\d+)?/g, "\"$1\":0")
    .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<iso>").replace(/[A-Z][a-z]{2}, \d\d [A-Z][a-z]{2} \d{4} \d\d:\d\d:\d\d GMT/g, "<date>")
    // The request headers that describe this machine: placeholders in their place.
    .replace(/"(x-client-language|x-client-timezone|x-os-category|x-os-version|x-platform)":"[^"]*"/gi, (_, header: string) => `"${header}":"${header.toUpperCase().replaceAll("-", "_")}"`)
    .replace(/"ZCode\/\d+\.\d+\.\d+"/g, "\"ZCode/<version>\"").replace(/"x-zcode-app-version":"[^"]*"/g, "\"x-zcode-app-version\":\"<version>\"");
  return masked.trimEnd().split("\n").map((line) => { try { return JSON.parse(line); } catch { return line; } });
};
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const short = (v: unknown) => JSON.stringify(v)?.slice(0, 220);
const paths = (a: unknown, b: unknown, at: string): string[] => {
  if (JSON.stringify(a) === JSON.stringify(b)) return [];
  if (Array.isArray(a) && Array.isArray(b) && a.length === b.length) return a.flatMap((item, i) => paths(item, b[i], `${at}[${i}]`));
  if (!isObject(a) || !isObject(b)) return [`${at}: original ${short(a)} | polybius ${short(b)}`];
  const inner = [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((key) => paths(a[key], b[key], `${at}.${key}`));
  const [left, right] = [Object.keys(a).filter((key) => key in b), Object.keys(b).filter((key) => key in a)];
  return left.join() === right.join() ? inner : [...inner, `${at}: ORDER original ${left} | polybius ${right}`];
};
const scenarios: [string, string[]][] = [
  ["plain", ["-p", "PLAIN"]], ["reason", ["-p", "REASON"]], ["read", ["-p", "READFILE"]], ["retry", ["-p", "RETRYONCE"]],
  ["bad-request", ["-p", "BADREQUEST"]], ["write-refused", ["-p", "WRITEFILE", "--mode", "build"]], ["attach", ["-p", "PLAIN", "--attach", "<project>/note.txt"]],
];
const only = process.argv[2];
const LOG: string[] = [];
// `stream_compare.ts http`: the error of the failed turn for six statuses and three bodies
// (http_errors.out: [status, body, error of the original]; error.stack has no counterpart here).
if (only === "http") {
  let equal = 0, different = 0;
  const failed = (lines: unknown[]) => {
    const line = lines.find((l) => (l as { type?: string }).type === "turn.failed") as { payload?: { error?: Record<string, unknown> } } | undefined;
    const { stack: _, ...rest } = line?.payload?.error ?? { missing: lines.length };
    return rest;
  };
  for (const status of [400, 401, 403, 404, 429, 500]) for (const body of ["FULL", "MESSAGE", "NONE"]) {
    const argv = ["-p", `HTTP${status}${body}`];
    const original = failed(await run("original", "http", argv));
    const port = failed(await run("polybius", "http", argv));
    LOG.push(JSON.stringify([status, body, original]));
    const found = paths(original, port, "error");
    if (found.length === 0) equal += 1; else different += 1;
    for (const path of found) console.log(`${status} ${body} ${path}`);
  }
  console.log(`http errors: ${equal} equal, ${different} different`);
  writeFileSync(`${here}/http_errors.out`, LOG.join("\n") + "\n");
  server.stop(true);
  process.exit(0);
}
// `stream_compare.ts order [original|polybius] [n]`: the orders of the events of the scenario
// read between the tool call and its result, over n runs, each with its count.
if (only === "order") {
  const program = process.argv[3] === "polybius" ? "polybius" : "original";
  const seen = new Map<string, number>();
  for (let i = 0; i < Number(process.argv[4] ?? 20); i++) {
    const kinds = (await run(program, "order", ["-p", process.argv[5] === "slow" ? "SLOWREADFILE" : "READFILE"])).map((line) => {
      const { type, payload } = line as { type?: string; payload?: Record<string, unknown> };
      return String(payload?.status ?? payload?.type ?? payload?.kind ?? type);
    });
    const key = kinds.slice(kinds.indexOf("tool_call") + 1, kinds.indexOf("result")).join(" ");
    seen.set(key, (seen.get(key) ?? 0) + 1);
  }
  const rows = [...seen].map(([key, count]) => `${program} ${count}: ${key}`);
  console.log(rows.join("\n"));
  writeFileSync(`${here}/read_order_${program}${process.argv[5] === "slow" ? "_slow" : ""}.out`, rows.join("\n") + "\n");
  server.stop(true);
  process.exit(0);
}
for (const [name, argv] of scenarios) {
  if (only && only !== name) continue;
  const original = await run("original", name, argv);
  const port = await run("polybius", name, argv);
  original.forEach((line, i) => LOG.push(JSON.stringify([name, i + 1, line])));
  const kinds = (lines: unknown[]) => lines.map((line, i) => {
    const { type, payload } = line as { type?: string; payload?: Record<string, unknown> };
    return `${i + 1} ${type} ${payload?.type ?? payload?.kind ?? ""} ${payload?.status ?? ""}`;
  });
  const [left, right] = [kinds(original), kinds(port)];
  writeFileSync(`${scratch}/order-${name}.txt`, left.map((line, i) => `${line.padEnd(60)}| ${right[i] ?? ""}`).join("\n") + "\n");
  const found = Array.from({ length: Math.max(original.length, port.length) }).flatMap((_, i) => paths(original[i], port[i], `${i + 1} ${(original[i] as { type?: string })?.type}`));
  console.log(`== ${name}: lines ${original.length} | ${port.length}, differences ${found.length}`);
  for (const path of found) console.log(`  ${path}`);
}
server.stop(true);
if (!only) writeFileSync(`${here}/stream_compare.out`, LOG.join("\n") + "\n");
process.exit(0);
